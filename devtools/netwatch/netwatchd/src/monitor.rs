//! The monitor: tables of pending DNS queries, flows, UDP endpoints and address names;
//! one event per new connection, DNS query and answer, TLS server name and plain HTTP
//! request; the log writer and the control socket. Field for field the events of the
//! Python daemon (carbonian-netwatch reads both).

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::IpAddr;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::json::Json;
use crate::parse::{self, Pkt};
use crate::{procfs, sys};

pub const SOCK_PATH: &str = "/run/carbonian-netwatch/control.sock";
const SYN: u8 = 0x02;
const ACK: u8 = 0x10;
const DNS_PORTS: [u16; 3] = [53, 5353, 5355];
const FLOW_TTL: f64 = 180.0;
const UDP_TTL: f64 = 120.0;
const RESOLVERS: [&str; 9] = [
    "systemd-resolve",
    "tailscaled",
    "dnsmasq",
    "unbound",
    "named",
    "stubby",
    "dnscrypt-proxy",
    "pdnsd",
    "knot-resolver",
];

pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

fn round_to(x: f64, places: i32) -> f64 {
    let m = 10f64.powi(places);
    (x * m).round() / m
}

pub fn day_of(t: f64) -> String {
    let (y, mo, d, ..) = sys::localtime(t.floor() as i64);
    format!("{y:04}-{mo:02}-{d:02}")
}

/// `2026-10-29T14:03:07.123-0300`, like the Python daemon's `time` field.
#[expect(clippy::many_single_char_names, reason = "the parts of a date")]
fn local_stamp(t: f64) -> String {
    let (y, mo, d, h, mi, s, off) = sys::localtime(t.floor() as i64);
    let ms = ((t.rem_euclid(1.0)) * 1000.0) as u32;
    let sign = if off < 0 { '-' } else { '+' };
    let off = off.abs();
    format!(
        "{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{ms:03}{sign}{:02}{:02}",
        off / 3600,
        off % 3600 / 60
    )
}

// ---------------------------------------------------------------- scope (Python 3.13 ipaddress)

fn in4(a: u32, net: [u8; 4], len: u32) -> bool {
    let n = u32::from_be_bytes(net);
    len == 0 || (a ^ n) >> (32 - len) == 0
}

fn in6(a: u128, net: u128, len: u32) -> bool {
    len == 0 || (a ^ net) >> (128 - len) == 0
}

fn private4(a: std::net::Ipv4Addr) -> bool {
    const NETS: [([u8; 4], u32); 14] = [
        ([0, 0, 0, 0], 8),
        ([10, 0, 0, 0], 8),
        ([127, 0, 0, 0], 8),
        ([169, 254, 0, 0], 16),
        ([172, 16, 0, 0], 12),
        ([192, 0, 0, 0], 24),
        ([192, 0, 0, 170], 31),
        ([192, 0, 2, 0], 24),
        ([192, 168, 0, 0], 16),
        ([198, 18, 0, 0], 15),
        ([198, 51, 100, 0], 24),
        ([203, 0, 113, 0], 24),
        ([240, 0, 0, 0], 4),
        ([255, 255, 255, 255], 32),
    ];
    let x = u32::from(a);
    NETS.iter().any(|&(n, l)| in4(x, n, l))
        && !(in4(x, [192, 0, 0, 9], 32) || in4(x, [192, 0, 0, 10], 32))
}

fn private6(a: std::net::Ipv6Addr) -> bool {
    const NETS: [(u128, u32); 11] = [
        (1, 128),
        (0, 128),
        (0xffff_0000_0000, 96),
        (0x0064_ff9b_0001 << 80, 48),
        (0x0100 << 112, 64),
        (0x2001 << 112, 23),
        (0x2001_0db8 << 96, 32),
        (0x2002 << 112, 16),
        (0x3fff << 112, 20),
        (0xfc00 << 112, 7),
        (0xfe80 << 112, 10),
    ];
    const EXCEPT: [(u128, u32); 6] = [
        ((0x2001_0001 << 96) | 1, 128),
        ((0x2001_0001 << 96) | 2, 128),
        (0x2001_0003 << 96, 32),
        (0x2001_0004_0112 << 80, 48),
        (0x2001_0020 << 96, 28),
        (0x2001_0030 << 96, 28),
    ];
    let x = u128::from(a);
    NETS.iter().any(|&(n, l)| in6(x, n, l)) && !EXCEPT.iter().any(|&(n, l)| in6(x, n, l))
}

/// `loopback`, `multicast`, `lan` or `wan`, decided as the Python daemon's `scope_of`.
pub fn scope_of(ip: &str) -> &'static str {
    let Ok(a) = ip.parse::<IpAddr>() else {
        return "wan";
    };
    // An IPv4-mapped IPv6 address answers as its IPv4 address (Python 3.13).
    let v4 = match a {
        IpAddr::V4(v) => Some(v),
        IpAddr::V6(v) => v.to_ipv4_mapped(),
    };
    let (loopback, multicast, private, link_local) = match (v4, a) {
        (Some(v), _) => (
            v.is_loopback(),
            v.is_multicast(),
            private4(v),
            v.is_link_local(),
        ),
        (None, IpAddr::V6(v)) => (
            v.is_loopback(),
            v.is_multicast(),
            private6(v),
            (u128::from(v) >> 118) == (0xfe80 >> 6),
        ),
        (None, IpAddr::V4(_)) => unreachable!("an IPv4 address always has v4"),
    };
    let text = a.to_string();
    if loopback {
        "loopback"
    } else if multicast || text == "255.255.255.255" || (text.ends_with(".255") && private) {
        "multicast"
    } else if private || link_local {
        "lan"
    } else {
        "wan"
    }
}

// ---------------------------------------------------------------- log writer

#[derive(Debug)]
pub struct Writer {
    dir: String,
    gid: u32,
    day: String,
    file: Option<File>,
}

impl Writer {
    pub fn new(dir: &str) -> io::Result<Writer> {
        let gid = sys::group_gid("adm").unwrap_or(0);
        fs::create_dir_all(dir)?;
        std::os::unix::fs::chown(dir, Some(0), Some(gid))?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o750))?;
        Ok(Writer {
            dir: dir.to_string(),
            gid,
            day: String::new(),
            file: None,
        })
    }

    fn write(&mut self, ev: &Json, ts: f64) -> io::Result<()> {
        let day = day_of(ts);
        if day != self.day || self.file.is_none() {
            let path = format!("{}/{day}.jsonl", self.dir);
            let f = OpenOptions::new()
                .append(true)
                .create(true)
                .mode(0o640)
                .open(path)?;
            std::os::unix::fs::fchown(&f, Some(0), Some(self.gid))?;
            f.set_permissions(fs::Permissions::from_mode(0o640))?;
            self.file = Some(f);
            self.day = day;
        }
        let mut line = ev.dump();
        line.push('\n');
        match &mut self.file {
            Some(f) => f.write_all(line.as_bytes()),
            None => Ok(()),
        }
    }

    /// Day files older than `keep` seconds, except today's.
    pub fn purge(&self, keep: f64) {
        let cut = now() - keep;
        let today = day_of(now());
        for f in log_files(&self.dir) {
            let p = format!("{}/{f}", self.dir);
            let old = fs::metadata(&p)
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .is_some_and(|d| d.as_secs_f64() < cut);
            if old && f[..10] != today {
                let _ = fs::remove_file(p);
            }
        }
    }
}

fn log_files(dir: &str) -> Vec<String> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<String> = rd
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|f| {
            let b = f.as_bytes();
            b.len() == 16
                && b.ends_with(b".jsonl")
                && b[4] == b'-'
                && b[7] == b'-'
                && [0, 1, 2, 3, 5, 6, 8, 9]
                    .iter()
                    .all(|&i| b[i].is_ascii_digit())
        })
        .collect();
    v.sort();
    v
}

// ---------------------------------------------------------------- shared with the control thread

#[derive(Debug, Default)]
pub struct Counts {
    pub packets: AtomicU64,
    pub events: AtomicU64,
    pub errors: AtomicU64,
    pub unresolved: AtomicU64,
    pub drops: AtomicU64,
}

impl Counts {
    fn json(&self) -> Json {
        let mut o = Json::obj();
        for (k, v) in [
            ("packets", &self.packets),
            ("events", &self.events),
            ("errors", &self.errors),
            ("unresolved", &self.unresolved),
            ("drops", &self.drops),
        ] {
            o.set(k, v.load(Ordering::Relaxed));
        }
        o
    }
}

#[derive(Debug)]
pub struct Shared {
    writer: Mutex<Writer>,
    pub count: Counts,
    pub since: f64,
    pub ifaces: Vec<String>,
}

impl Shared {
    pub fn new(writer: Writer, ifaces: Vec<String>) -> Shared {
        Shared {
            writer: Mutex::new(writer),
            count: Counts::default(),
            since: now(),
            ifaces,
        }
    }

    /// Writes one event, `ts` and `time` first.
    pub fn emit(&self, ev: Json) {
        let t = now();
        let mut d = Json::obj();
        d.set("ts", round_to(t, 3))
            .set("time", local_stamp(t))
            .extend(ev);
        let mut w = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(e) = w.write(&d, t) {
            eprintln!("carbonian-netwatchd: cannot write the log: {e}");
        }
        self.count.events.fetch_add(1, Ordering::Relaxed);
    }

    pub fn purge(&self, keep: f64) {
        self.writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .purge(keep);
    }
}

// ---------------------------------------------------------------- the monitor

#[derive(Debug)]
struct Flow {
    id: String,
    t: f64,
    proc_: Option<Json>,
    seen: u32,
}

#[derive(Debug, Clone)]
struct Owner {
    proc_: Option<Json>,
    uid: Option<u32>,
}

type FlowKey = (String, u16, String, u16);
/// (local address, local port, remote address, remote port, uid) of an open TCP socket.
type OpenTcp = (String, u16, String, u16, u32);
type DnsKey = (String, u16, String, u16, String, String);

#[derive(Debug)]
pub struct Monitor {
    pub shared: Arc<Shared>,
    names: HashMap<String, (String, f64, &'static str)>,
    pending: HashMap<DnsKey, (Owner, f64)>,
    flows: HashMap<FlowKey, Flow>,
    udp: HashMap<FlowKey, Flow>,
    other: HashMap<(String, String), f64>,
    sockcache: HashMap<(String, String, u16), (Owner, f64)>,
    pub err_t: f64,
}

fn proc_fields(o: &Owner) -> Json {
    let mut d = Json::obj();
    if let Some(p) = &o.proc_ {
        d.set("proc", p.clone());
        return d;
    }
    d.set("proc", Json::Null).set("attrib", "unresolved");
    if let Some(uid) = o.uid {
        d.set("uid", uid).set("user", procfs::user_name(uid));
    }
    d
}

fn flow_id(proto: &str, p: &Pkt) -> String {
    format!(
        "{proto} {}:{}>{}:{}",
        p.src,
        port(p.sport),
        p.dst,
        port(p.dport)
    )
}

fn port(p: Option<u16>) -> String {
    p.map_or_else(|| "None".into(), |x| x.to_string())
}

fn key_of(p: &Pkt) -> FlowKey {
    (
        p.src.clone(),
        p.sport.unwrap_or(0),
        p.dst.clone(),
        p.dport.unwrap_or(0),
    )
}

impl Monitor {
    pub fn new(shared: Arc<Shared>) -> Monitor {
        Monitor {
            shared,
            names: HashMap::new(),
            pending: HashMap::new(),
            flows: HashMap::new(),
            udp: HashMap::new(),
            other: HashMap::new(),
            sockcache: HashMap::new(),
            err_t: 0.0,
        }
    }

    fn emit(&self, ev: Json) {
        self.shared.emit(ev);
    }

    fn attribute(&mut self, proto: &str, p: &Pkt, cache_s: f64) -> Owner {
        let sport = p.sport.unwrap_or(0);
        let key = (proto.to_string(), p.src.clone(), sport);
        if let Some((o, t)) = self.sockcache.get(&key)
            && now() - t < cache_s
        {
            return o.clone();
        }
        let mut o = Owner {
            proc_: None,
            uid: None,
        };
        if let Some((inode, uid)) =
            procfs::find_socket(proto, p.ver, &p.src, sport, Some(&p.dst), p.dport)
        {
            o.uid = Some(uid);
            o.proc_ = procfs::pid_for_inode(inode).and_then(procfs::proc_info);
        }
        if o.proc_.is_none() {
            self.shared.count.unresolved.fetch_add(1, Ordering::Relaxed);
        }
        if cache_s > 0.0 {
            self.sockcache.insert(key, (o.clone(), now()));
        }
        o
    }

    fn learn(&mut self, ip: &str, name: &str, ttl: u32) {
        self.names.insert(
            ip.to_string(),
            (
                name.to_string(),
                now() + f64::from(ttl.max(60)) + 600.0,
                "dns",
            ),
        );
    }

    fn name_of(&self, ip: &str) -> (Option<String>, Option<&'static str>) {
        match self.names.get(ip) {
            Some((n, exp, src)) if *exp > now() => (Some(n.clone()), Some(*src)),
            _ => (None, None),
        }
    }

    /// One captured frame; `raw_ip` when the interface has no link header (tun, `WireGuard`,
    /// Tailscale, PPP): the frame starts at the IP header.
    pub fn handle(&mut self, data: &[u8], ifname: &str, pkttype: u8, raw_ip: bool) {
        self.shared.count.packets.fetch_add(1, Ordering::Relaxed);
        let parsed = if raw_ip {
            parse::parse_raw_ip(data)
        } else {
            parse::parse_packet(data)
        };
        let Some(p) = parsed else {
            return;
        };
        let lo = ifname == "lo";
        if pkttype == sys::PACKET_OUTGOING {
            self.outgoing(&p, ifname, lo);
        } else if pkttype == sys::PACKET_HOST
            && !lo
            && (p.proto == "udp" || p.proto == "tcp")
            && p.sport.is_some_and(|s| DNS_PORTS.contains(&s))
            && !p.payload.is_empty()
        {
            self.dns(&p, ifname, true);
        }
    }

    fn outgoing(&mut self, p: &Pkt, ifname: &str, lo: bool) {
        match p.proto.as_str() {
            "tcp" => self.tcp(p, ifname, lo),
            "udp" => self.udp_out(p, ifname, lo),
            "icmp" | "icmp6" | "igmp" | "sctp" | "gre" | "esp" => self.other_out(p, ifname, lo),
            x if x.bytes().all(|c| c.is_ascii_digit()) => self.other_out(p, ifname, lo),
            _ => {}
        }
    }

    fn other_out(&mut self, p: &Pkt, ifname: &str, lo: bool) {
        let k = (p.proto.clone(), p.dst.clone());
        let t = now();
        if t - self.other.get(&k).copied().unwrap_or(0.0) > 60.0 {
            if p.proto == "icmp6" && p.icmp.is_some_and(|(ty, _)| matches!(ty, 133..=136 | 143)) {
                return; // neighbour and router chatter, link-local
            }
            if p.proto == "igmp" {
                return;
            }
            self.other.insert(k, t);
            self.conn(p, ifname, lo, None);
        }
    }

    fn conn(&mut self, p: &Pkt, ifname: &str, lo: bool, flow: Option<&str>) -> Option<Json> {
        let o = if p.proto == "tcp" || p.proto == "udp" {
            let proto = p.proto.clone();
            self.attribute(&proto, p, 0.0)
        } else {
            Owner {
                proc_: None,
                uid: None,
            }
        };
        let (name, nsrc) = self.name_of(&p.dst);
        let mut ev = Json::obj();
        ev.set("ev", "conn")
            .set("proto", p.proto.as_str())
            .set("iface", ifname)
            .set("src", p.src.as_str())
            .set("sport", p.sport)
            .set("dst", p.dst.as_str())
            .set("dport", p.dport)
            .set("scope", if lo { "loopback" } else { scope_of(&p.dst) })
            .set("name", name)
            .set("name_src", nsrc)
            .set("flow", flow);
        if let Some((a, b)) = p.icmp {
            ev.set("icmp", vec![u32::from(a), u32::from(b)]);
        }
        ev.extend(proc_fields(&o));
        self.emit(ev);
        o.proc_
    }

    fn tcp(&mut self, p: &Pkt, ifname: &str, lo: bool) {
        let key = key_of(p);
        let t = now();
        if p.flags & SYN != 0 && p.flags & ACK == 0 {
            if self.flows.get(&key).is_some_and(|f| t - f.t < 2.0) {
                return; // SYN retransmission
            }
            let fid = flow_id("tcp", p);
            let proc_ = self.conn(p, ifname, lo, Some(&fid));
            self.flows.insert(
                key,
                Flow {
                    id: fid,
                    t,
                    proc_,
                    seen: 0,
                },
            );
            return;
        }
        if p.payload.is_empty() {
            return;
        }
        if !self.flows.contains_key(&key) {
            // the SYN was missed (started later, or a flow seen only from here on)
            if !(p.payload[0] == 0x16 || parse::is_http_start(&p.payload)) {
                return;
            }
            let o = self.attribute("tcp", p, 0.0);
            self.flows.insert(
                key.clone(),
                Flow {
                    id: flow_id("tcp", p),
                    t,
                    proc_: o.proc_,
                    seen: 0,
                },
            );
        }
        let (id, proc_) = {
            let Some(fl) = self.flows.get_mut(&key) else {
                return;
            };
            if fl.seen >= 3 {
                return;
            }
            fl.seen += 1;
            fl.t = t;
            (fl.id.clone(), fl.proc_.clone())
        };
        if p.dport == Some(53) {
            self.dns(p, ifname, false);
            return;
        }
        let mut base = Json::obj();
        base.set("iface", ifname)
            .set("dst", p.dst.as_str())
            .set("dport", p.dport)
            .set("flow", id)
            .set("proc", proc_);
        let mut ev = Json::obj();
        if let Some(ch) = parse::parse_client_hello(&p.payload, true) {
            ev.set("ev", "tls").extend(base);
            ev.set("sni", ch.sni)
                .set("alpn", ch.alpn)
                .set("ech", ch.ech)
                .set(
                    "note",
                    ch.ech
                        .then_some("encrypted ClientHello: the real name is hidden"),
                );
        } else if let Some(h) = parse::parse_http_request(&p.payload) {
            ev.set("ev", "http").extend(base);
            ev.set("method", h.method)
                .set("target", h.target)
                .set("host", h.host)
                .set("url", h.url);
        } else {
            return;
        }
        if let Some(fl) = self.flows.get_mut(&key) {
            fl.seen = 3;
        }
        self.emit(ev);
    }

    fn udp_out(&mut self, p: &Pkt, ifname: &str, lo: bool) {
        let dns_dport = p.dport.is_some_and(|d| DNS_PORTS.contains(&d));
        let dns_sport = p.sport.is_some_and(|s| DNS_PORTS.contains(&s));
        if (dns_dport || (dns_sport && !p.payload.is_empty())) && self.dns(p, ifname, false) {
            return;
        }
        let t = now();
        let key = key_of(p);
        if self.udp.get(&key).is_none_or(|e| t - e.t > UDP_TTL) {
            let fid = flow_id("udp", p);
            let proc_ = self.conn(p, ifname, lo, Some(&fid));
            self.udp.insert(
                key.clone(),
                Flow {
                    id: fid,
                    t,
                    proc_,
                    seen: 0,
                },
            );
        }
        let Some(e) = self.udp.get_mut(&key) else {
            return;
        };
        e.t = t;
        if p.payload.is_empty() || e.seen >= 3 || dns_dport || p.payload.len() < 100 {
            return;
        }
        let Some(q) = parse::parse_quic_initial(&p.payload) else {
            if p.payload[0] & 0x80 != 0 {
                e.seen += 1;
            }
            return;
        };
        e.seen = 3;
        let mut ev = Json::obj();
        ev.set("ev", "tls")
            .set("quic", true)
            .set("iface", ifname)
            .set("dst", p.dst.as_str())
            .set("dport", p.dport)
            .set("flow", e.id.as_str())
            .set("proc", e.proc_.clone())
            .set("sni", q.sni)
            .set("alpn", q.alpn)
            .set("ech", q.ech);
        self.emit(ev);
    }

    fn dns(&mut self, p: &Pkt, ifname: &str, incoming: bool) -> bool {
        let port = if incoming { p.sport } else { p.dport };
        let mut transport = match port {
            Some(5353) => "mdns",
            Some(5355) => "llmnr",
            _ => "udp53",
        };
        let mut data: &[u8] = &p.payload;
        if p.proto == "tcp" {
            if data.len() < 14 {
                return false;
            }
            let n = usize::from(u16::from_be_bytes([data[0], data[1]]));
            if n > data.len() - 2 {
                return false;
            }
            data = &data[2..2 + n];
            transport = "tcp53";
        }
        let Some(m) = parse::parse_dns(data) else {
            return false;
        };
        let Some((qname, qtype)) = m.questions.first().cloned() else {
            return false;
        };
        let t = now();
        if incoming && !m.qr {
            return false; // somebody else's multicast question
        }
        let lo = ifname == "lo";
        let client_port = p.sport.unwrap_or(0);
        if !m.qr {
            let proto = if p.proto == "udp" { "udp" } else { "tcp" };
            let o = self.attribute(proto, p, 1.0);
            let key = (
                p.src.clone(),
                client_port,
                p.dst.clone(),
                m.id,
                qname.clone(),
                qtype.clone(),
            );
            self.pending.insert(key, (o.clone(), t));
            let resolver = o
                .proc_
                .as_ref()
                .and_then(|pr| {
                    pr.get("name")?
                        .as_str()
                        .map(|n| RESOLVERS.iter().any(|r| n.starts_with(r)))
                })
                .unwrap_or(false);
            let layer = if lo {
                "app->stub"
            } else if resolver {
                "forwarded"
            } else {
                "to-network"
            };
            let questions: Vec<Json> = m
                .questions
                .iter()
                .map(|(n, ty)| Json::Arr(vec![n.into(), ty.into()]))
                .collect();
            let mut ev = Json::obj();
            ev.set("ev", "dns_query")
                .set("iface", ifname)
                .set("transport", transport)
                .set("layer", layer)
                .set("qname", qname)
                .set("qtype", qtype)
                .set("questions", Json::Arr(questions))
                .set("resolver", p.dst.as_str())
                .set("client", format!("{}:{}", p.src, port_text(p.sport)))
                .extend(proc_fields(&o));
            self.emit(ev);
            return true;
        }
        let key = (
            p.dst.clone(),
            p.dport.unwrap_or(0),
            p.src.clone(),
            m.id,
            qname.clone(),
            qtype.clone(),
        );
        let pend = self.pending.remove(&key);
        if incoming && (transport == "mdns" || transport == "llmnr") && pend.is_none() {
            return true; // a neighbour's multicast answer to somebody else's question
        }
        for a in &m.answers {
            if a.rtype == "A" || a.rtype == "AAAA" {
                self.learn(&a.data, &qname, a.ttl);
            }
            for h in &a.hints {
                self.learn(h, &qname, a.ttl);
            }
        }
        let answers: Vec<Json> = m
            .answers
            .iter()
            .take(40)
            .map(|a| {
                let mut o = Json::obj();
                o.set("type", a.rtype.as_str())
                    .set("data", a.data.as_str())
                    .set("ttl", a.ttl);
                o
            })
            .collect();
        let mut ev = Json::obj();
        ev.set("ev", "dns_answer")
            .set("iface", ifname)
            .set("transport", transport)
            .set("layer", if lo { "stub->app" } else { "from-network" })
            .set("qname", qname)
            .set("qtype", qtype)
            .set("rcode", m.rcode)
            .set("answers", Json::Arr(answers))
            .set("resolver", p.src.as_str())
            .set(
                "latency_ms",
                pend.as_ref().map(|(_, t0)| round_to((t - t0) * 1000.0, 1)),
            );
        match &pend {
            Some((o, _)) => ev.extend(proc_fields(o)),
            None => ev.set("proc", Json::Null),
        };
        self.emit(ev);
        true
    }

    /// Forgets what has gone stale.
    pub fn tidy(&mut self) {
        let t = now();
        self.flows.retain(|_, f| t - f.t <= FLOW_TTL);
        self.udp.retain(|_, f| t - f.t <= UDP_TTL);
        self.sockcache.retain(|_, (_, c)| t - *c <= 5.0);
        self.pending.retain(|_, (_, c)| t - *c <= 30.0);
        self.names.retain(|_, (_, exp, _)| *exp >= t);
        self.other.retain(|_, c| t - *c <= 120.0);
    }

    /// Connections already open when the monitor starts, once each, marked preexisting.
    pub fn snapshot(&mut self) {
        let mut inodes: Vec<(u64, OpenTcp)> = Vec::new();
        for n in ["tcp", "tcp6"] {
            let Ok(text) = fs::read_to_string(format!("/proc/net/{n}")) else {
                continue;
            };
            for ln in text.lines().skip(1) {
                let p: Vec<&str> = ln.split_whitespace().collect();
                if p.len() <= 9 || p[3] != "01" {
                    continue;
                }
                let parts = (|| {
                    let (lh, lp) = p[1].split_once(':')?;
                    let (rh, rp) = p[2].split_once(':')?;
                    let rip = procfs::hex_ip(rh)?;
                    Some((
                        p[9].parse::<u64>().ok()?,
                        (
                            procfs::hex_ip(lh)?,
                            u16::from_str_radix(lp, 16).ok()?,
                            rip,
                            u16::from_str_radix(rp, 16).ok()?,
                            p[7].parse().ok()?,
                        ),
                    ))
                })();
                if let Some((inode, v)) = parts
                    && scope_of(&v.2) != "loopback"
                {
                    match inodes.iter_mut().find(|(i, _)| *i == inode) {
                        Some(slot) => slot.1 = v,
                        None => inodes.push((inode, v)),
                    }
                }
            }
        }
        if inodes.is_empty() {
            return;
        }
        let owners = procfs::socket_owners();
        for (inode, (ls, lp, rs, rp, uid)) in inodes.into_iter().take(500) {
            let o = Owner {
                proc_: owners.get(&inode).and_then(|&pid| procfs::proc_info(pid)),
                uid: Some(uid),
            };
            let (name, nsrc) = self.name_of(&rs);
            let mut ev = Json::obj();
            ev.set("ev", "conn")
                .set("proto", "tcp")
                .set("preexisting", true)
                .set("src", ls)
                .set("sport", lp)
                .set("dst", rs.as_str())
                .set("dport", rp)
                .set("scope", scope_of(&rs))
                .set("name", name)
                .set("name_src", nsrc)
                .extend(proc_fields(&o));
            self.emit(ev);
        }
    }

    pub fn stats(&self, drops: u64) {
        let c = &self.shared.count;
        c.drops.fetch_add(drops, Ordering::Relaxed);
        let mut ev = Json::obj();
        ev.set("ev", "stats").extend(c.json());
        ev.set("uptime_s", (now() - self.shared.since) as i64);
        self.emit(ev);
    }
}

fn port_text(p: Option<u16>) -> String {
    port(p)
}

// ---------------------------------------------------------------- control socket

/// `mark TEXT` writes a marker; `status` answers with counts. Runs on its own thread.
pub fn control_server(shared: &Arc<Shared>, path: &str) -> io::Result<()> {
    if let Some(d) = std::path::Path::new(path).parent() {
        fs::create_dir_all(d)?;
    }
    let _ = fs::remove_file(path);
    let srv = UnixListener::bind(path)?;
    std::os::unix::fs::chown(path, Some(0), Some(sys::group_gid("adm").unwrap_or(0)))?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o660))?;
    srv.set_nonblocking(true)?;
    while !sys::stopping() {
        if sys::poll_read(&[srv.as_raw_fd()], 1000)?.is_empty() {
            continue;
        }
        let Ok((mut c, _)) = srv.accept() else {
            continue;
        };
        let _ = c.set_nonblocking(false);
        let _ = c.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = c.set_write_timeout(Some(Duration::from_secs(2)));
        let uid = sys::peer_uid(c.as_raw_fd()).unwrap_or(u32::MAX);
        let mut buf = [0u8; 4096];
        let n = c.read(&mut buf).unwrap_or(0);
        let line = String::from_utf8_lossy(&buf[..n]).trim().to_string();
        let reply = if let Some(text) = line.strip_prefix("mark ") {
            let text: String = text
                .chars()
                .map(|ch| if (ch as u32) < 0x20 { ' ' } else { ch })
                .take(500)
                .collect();
            let mut ev = Json::obj();
            ev.set("ev", "mark")
                .set("text", text)
                .set("uid", uid)
                .set("user", procfs::user_name(uid));
            shared.emit(ev);
            "ok\n".to_string()
        } else if line == "status" {
            let mut st = Json::obj();
            st.set("pid", std::process::id())
                .set("since", shared.since)
                .set("count", shared.count.json())
                .set("ifaces", shared.ifaces.clone())
                .set("crypto", true)
                .set("impl", "rust");
            st.dump() + "\n"
        } else {
            "error unknown command\n".to_string()
        };
        let _ = c.write_all(reply.as_bytes());
    }
    let _ = fs::remove_file(path);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes() {
        for (ip, want) in [
            ("127.0.0.1", "loopback"),
            ("::1", "loopback"),
            ("10.1.2.3", "lan"),
            ("192.168.15.255", "multicast"),
            ("224.0.0.251", "multicast"),
            ("ff02::fb", "multicast"),
            ("fe80::1", "lan"),
            ("fd00::1", "lan"),
            ("192.0.2.1", "lan"),
            ("100.64.0.1", "wan"),
            ("93.184.216.34", "wan"),
            ("2606:4700::1", "wan"),
            ("::ffff:10.0.0.1", "lan"),
            ("nonsense", "wan"),
        ] {
            assert_eq!(scope_of(ip), want, "{ip}");
        }
    }

    #[test]
    fn stamp_shape() {
        let s = local_stamp(1_761_782_400.5);
        assert_eq!(s.len(), "2026-10-29T14:03:07.500-0300".len(), "{s}");
        assert!(s.contains(".500"));
    }
}
