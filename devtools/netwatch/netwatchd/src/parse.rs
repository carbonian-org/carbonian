//! Packet parsers: Ethernet/IP/TCP/UDP, DNS, the TLS `ClientHello`, a plain HTTP request
//! line and a QUIC v1 Initial. They never panic and never read past their input: every
//! read is checked, and a malformed packet gives `None`. They follow netwatchlib.py
//! field by field (tests/vectors.jsonl, made from it, holds them to that).

use std::net::{Ipv4Addr, Ipv6Addr};

// ---------------------------------------------------------------- byte access

fn at(b: &[u8], i: usize) -> Option<u8> {
    b.get(i).copied()
}

fn be16(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes([at(b, i)?, at(b, i.checked_add(1)?)?]))
}

fn be32(b: &[u8], i: usize) -> Option<u32> {
    let s = b.get(i..i.checked_add(4)?)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

/// `b[a:z]` with Python's clamping: never out of range, empty when a >= z.
pub fn slice(b: &[u8], a: usize, z: usize) -> &[u8] {
    let z = z.min(b.len());
    if a >= z { &[] } else { &b[a..z] }
}

/// `bytes.decode("ascii", "replace")`: one U+FFFD per byte above 0x7f.
pub fn ascii(b: &[u8]) -> String {
    b.iter()
        .map(|&c| if c < 0x80 { c as char } else { '\u{fffd}' })
        .collect()
}

/// `s[:n]` counted in characters.
pub fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

pub fn ip4(b: &[u8]) -> String {
    Ipv4Addr::new(b[0], b[1], b[2], b[3]).to_string()
}

pub fn ip6(b: &[u8]) -> String {
    let mut a = [0u8; 16];
    a.copy_from_slice(&b[..16]);
    Ipv6Addr::from(a).to_string()
}

// ---------------------------------------------------------------- packets

#[derive(Clone, Debug, Default)]
pub struct Pkt {
    pub ver: u8,
    pub proto: String,
    pub src: String,
    pub dst: String,
    pub sport: Option<u16>,
    pub dport: Option<u16>,
    pub flags: u8,
    pub payload: Vec<u8>,
    pub icmp: Option<(u8, u8)>,
}

pub fn proto_name(n: u8) -> String {
    match n {
        1 => "icmp",
        2 => "igmp",
        6 => "tcp",
        17 => "udp",
        41 => "ip6in4",
        47 => "gre",
        50 => "esp",
        58 => "icmp6",
        132 => "sctp",
        136 => "udplite",
        _ => return n.to_string(),
    }
    .to_string()
}

/// A frame of an interface with no link header (tun, `WireGuard`, PPP): IPv4 or IPv6 by
/// the version nibble.
pub fn parse_raw_ip(buf: &[u8]) -> Option<Pkt> {
    match at(buf, 0)? >> 4 {
        4 => ipv4(buf, 0),
        6 => ipv6(buf, 0),
        _ => None,
    }
}

/// An Ethernet frame (VLAN tags skipped) to a packet, or None.
pub fn parse_packet(buf: &[u8]) -> Option<Pkt> {
    if buf.len() < 14 {
        return None;
    }
    let mut et = be16(buf, 12)?;
    let mut off = 14;
    while (et == 0x8100 || et == 0x88A8) && buf.len() >= off + 4 {
        et = be16(buf, off + 2)?;
        off += 4;
    }
    match et {
        0x0800 => ipv4(buf, off),
        0x86DD => ipv6(buf, off),
        _ => None,
    }
}

fn l4(mut p: Pkt, proto: u8, data: &[u8]) -> Option<Pkt> {
    p.proto = proto_name(proto);
    match proto {
        6 => {
            if data.len() < 20 {
                return None;
            }
            p.sport = Some(be16(data, 0)?);
            p.dport = Some(be16(data, 2)?);
            let doff = (data[12] >> 4) as usize * 4;
            if doff < 20 || doff > data.len() {
                return None;
            }
            p.flags = data[13];
            p.payload = data[doff..].to_vec();
        }
        17 | 136 => {
            if data.len() < 8 {
                return None;
            }
            p.sport = Some(be16(data, 0)?);
            p.dport = Some(be16(data, 2)?);
            p.payload = data[8..].to_vec();
        }
        1 | 58 => {
            if data.len() < 2 {
                return None;
            }
            p.icmp = Some((data[0], data[1]));
        }
        _ => {}
    }
    Some(p)
}

fn ipv4(buf: &[u8], off: usize) -> Option<Pkt> {
    if buf.len() < off + 20 || buf[off] >> 4 != 4 {
        return None;
    }
    let ihl = (buf[off] & 15) as usize * 4;
    if ihl < 20 {
        return None;
    }
    let total = be16(buf, off + 2)? as usize;
    if be16(buf, off + 6)? & 0x1FFF != 0 {
        return None; // a fragment after the first
    }
    let proto = buf[off + 9];
    let p = Pkt {
        ver: 4,
        src: ip4(&buf[off + 12..]),
        dst: ip4(&buf[off + 16..]),
        ..Default::default()
    };
    let end = if total > 0 && total <= buf.len() - off {
        off + total
    } else {
        buf.len()
    };
    l4(p, proto, slice(buf, off + ihl, end))
}

fn ipv6(buf: &[u8], off: usize) -> Option<Pkt> {
    if buf.len() < off + 40 || buf[off] >> 4 != 6 {
        return None;
    }
    let plen = be16(buf, off + 4)? as usize;
    let mut nh = buf[off + 6];
    let p = Pkt {
        ver: 6,
        src: ip6(&buf[off + 8..]),
        dst: ip6(&buf[off + 24..]),
        ..Default::default()
    };
    let mut pos = off + 40;
    let end = if plen > 0 && plen <= buf.len() - pos {
        pos + plen
    } else {
        buf.len()
    };
    for _ in 0..8 {
        match nh {
            0 | 43 | 60 => {
                if pos + 2 > end {
                    return None;
                }
                let ln = buf[pos + 1] as usize;
                nh = buf[pos];
                pos += (ln + 1) * 8;
            }
            44 => {
                if pos + 8 > end {
                    return None;
                }
                if be16(buf, pos + 2)? >> 3 != 0 {
                    return None;
                }
                nh = buf[pos];
                pos += 8;
            }
            _ => break,
        }
    }
    l4(p, nh, slice(buf, pos, end))
}

// ---------------------------------------------------------------- DNS

pub fn qtype_name(n: u16) -> String {
    match n {
        1 => "A",
        2 => "NS",
        5 => "CNAME",
        6 => "SOA",
        12 => "PTR",
        15 => "MX",
        16 => "TXT",
        28 => "AAAA",
        33 => "SRV",
        35 => "NAPTR",
        43 => "DS",
        46 => "RRSIG",
        47 => "NSEC",
        48 => "DNSKEY",
        64 => "SVCB",
        65 => "HTTPS",
        99 => "SPF",
        255 => "ANY",
        257 => "CAA",
        252 => "AXFR",
        250 => "TSIG",
        41 => "OPT",
        _ => return format!("TYPE{n}"),
    }
    .to_string()
}

fn rcode_name(n: u16) -> String {
    match n {
        0 => "NOERROR",
        1 => "FORMERR",
        2 => "SERVFAIL",
        3 => "NXDOMAIN",
        4 => "NOTIMP",
        5 => "REFUSED",
        _ => return format!("RCODE{n}"),
    }
    .to_string()
}

/// A (possibly compressed) name at `pos`: the name and the position after it.
fn dns_name(msg: &[u8], mut pos: usize) -> Option<(String, usize)> {
    let mut labels: Vec<String> = Vec::new();
    let mut jumped = false;
    let mut end = pos;
    let mut done = false;
    for _ in 0..128 {
        let ln = at(msg, pos)?;
        if ln == 0 {
            pos += 1;
            done = true;
            break;
        }
        if ln & 0xC0 == 0xC0 {
            let ptr = (((ln & 0x3F) as usize) << 8) | at(msg, pos + 1)? as usize;
            if !jumped {
                end = pos + 2;
            }
            jumped = true;
            if ptr >= msg.len() {
                return None;
            }
            pos = ptr;
            continue;
        }
        if ln & 0xC0 != 0 {
            return None;
        }
        let ln = ln as usize;
        if pos + 1 + ln > msg.len() {
            return None;
        }
        labels.push(ascii(&msg[pos + 1..pos + 1 + ln]));
        pos += 1 + ln;
    }
    if !done {
        return None; // too long, or a pointer loop
    }
    if !jumped {
        end = pos;
    }
    let name = labels.join(".").to_ascii_lowercase();
    Some((if name.is_empty() { ".".into() } else { name }, end))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub name: String,
    pub rtype: String,
    pub ttl: u32,
    pub data: String,
    pub hints: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dns {
    pub id: u16,
    pub qr: bool,
    pub rcode: String,
    pub questions: Vec<(String, String)>,
    pub answers: Vec<Answer>,
}

fn svcb(msg: &[u8], pos: usize, end: usize) -> Option<(String, Vec<String>)> {
    let prio = be16(msg, pos)?;
    let (target, mut pos) = dns_name(msg, pos + 2)?;
    let mut parts = vec![format!("{} {}", prio, target)];
    let mut hints = Vec::new();
    while pos + 4 <= end {
        let key = be16(msg, pos)?;
        let ln = be16(msg, pos + 2)? as usize;
        let val = slice(msg, pos + 4, pos + 4 + ln);
        pos += 4 + ln;
        match key {
            1 => {
                let mut alpn = Vec::new();
                let mut i = 0;
                while i < val.len() {
                    let n = val[i] as usize;
                    alpn.push(ascii(slice(val, i + 1, i + 1 + n)));
                    i += 1 + n;
                }
                parts.push(format!("alpn={}", alpn.join(",")));
            }
            4 => {
                let mut i = 0;
                while i + 3 < val.len() {
                    hints.push(ip4(&val[i..]));
                    i += 4;
                }
            }
            6 => {
                let mut i = 0;
                while i + 15 < val.len() {
                    hints.push(ip6(&val[i..]));
                    i += 16;
                }
            }
            5 => parts.push("ech".into()),
            _ => {}
        }
    }
    if !hints.is_empty() {
        parts.push(format!("hints={}", hints.join(",")));
    }
    Some((parts.join(" "), hints))
}

/// A DNS message, or None when malformed.
pub fn parse_dns(msg: &[u8]) -> Option<Dns> {
    if msg.len() < 12 {
        return None;
    }
    let tid = be16(msg, 0)?;
    let flags = be16(msg, 2)?;
    let (qd, an, ns, ar) = (be16(msg, 4)?, be16(msg, 6)?, be16(msg, 8)?, be16(msg, 10)?);
    if qd > 16 || an > 256 || ns > 256 || ar > 256 || (flags >> 11) & 15 > 5 {
        return None;
    }
    let mut pos = 12;
    let mut questions = Vec::new();
    for _ in 0..qd {
        let (name, p) = dns_name(msg, pos)?;
        let qt = be16(msg, p)?;
        be16(msg, p + 2)?;
        pos = p + 4;
        questions.push((name, qtype_name(qt)));
    }
    let mut answers = Vec::new();
    for _ in 0..an {
        let (name, p) = dns_name(msg, pos)?;
        let rt = be16(msg, p)?;
        be16(msg, p + 2)?;
        let ttl = be32(msg, p + 4)?;
        let rl = be16(msg, p + 8)? as usize;
        pos = p + 10;
        if pos + rl > msg.len() {
            return None;
        }
        let rd = pos;
        let mut hints = Vec::new();
        let data = match rt {
            1 if rl == 4 => ip4(&msg[rd..]),
            28 if rl == 16 => ip6(&msg[rd..]),
            2 | 5 | 12 => dns_name(msg, rd)?.0,
            15 => format!("{} {}", be16(msg, rd)?, dns_name(msg, rd + 2)?.0),
            64 | 65 => {
                let (d, h) = svcb(msg, rd, rd + rl)?;
                hints = h;
                d
            }
            16 => {
                let mut txt = Vec::new();
                let mut i = rd;
                while i < rd + rl {
                    let n = msg[i] as usize;
                    txt.push(String::from_utf8_lossy(slice(msg, i + 1, i + 1 + n)).into_owned());
                    i += 1 + n;
                }
                cut(&txt.join(" "), 200)
            }
            33 if rl > 6 => format!(
                "{} {} {} {}",
                be16(msg, rd)?,
                be16(msg, rd + 2)?,
                be16(msg, rd + 4)?,
                dns_name(msg, rd + 6)?.0
            ),
            _ => format!("({rl} bytes)"),
        };
        pos += rl;
        if rt == 41 {
            continue;
        }
        answers.push(Answer {
            name,
            rtype: qtype_name(rt),
            ttl,
            data,
            hints,
        });
    }
    Some(Dns {
        id: tid,
        qr: flags & 0x8000 != 0,
        rcode: rcode_name(flags & 15),
        questions,
        answers,
    })
}

// ---------------------------------------------------------------- TLS

#[derive(Clone, Debug, PartialEq)]
pub struct Hello {
    pub sni: Option<String>,
    pub alpn: Vec<String>,
    pub ech: bool,
}

/// A TLS `ClientHello` (a record, or a bare handshake message when `record` is false):
/// tolerant of a message cut short; None when it is not a `ClientHello`.
pub fn parse_client_hello(data: &[u8], record: bool) -> Option<Hello> {
    let data = if record {
        if data.len() < 6 || data[0] != 0x16 || data[1] != 3 || data[2] > 4 {
            return None;
        }
        &data[5..]
    } else {
        data
    };
    if data.len() < 4 || data[0] != 1 {
        return None;
    }
    let mut pos = 4 + 2 + 32;
    pos += 1 + at(data, pos)? as usize;
    pos += 2 + be16(data, pos)? as usize;
    pos += 1 + at(data, pos)? as usize;
    let total = be16(data, pos)? as usize;
    pos += 2;
    let mut out = Hello {
        sni: None,
        alpn: Vec::new(),
        ech: false,
    };
    let end = data.len().min(pos + total);
    while pos + 4 <= end {
        let et = be16(data, pos)?;
        let el = be16(data, pos + 2)? as usize;
        let body = slice(data, pos + 4, pos + 4 + el);
        pos += 4 + el;
        if et == 0 && body.len() >= 5 {
            let ln = be16(body, 3)? as usize;
            if body[2] == 0 {
                out.sni = Some(ascii(slice(body, 5, 5 + ln)).to_ascii_lowercase());
            }
        } else if et == 16 && body.len() >= 3 {
            let mut i = 2;
            while i < body.len() {
                let n = body[i] as usize;
                out.alpn.push(ascii(slice(body, i + 1, i + 1 + n)));
                i += 1 + n;
            }
        } else if et == 0xFE0D {
            out.ech = true;
        }
    }
    Some(out)
}

// ---------------------------------------------------------------- HTTP

pub const HTTP_METHODS: [&[u8]; 8] = [
    b"GET ",
    b"POST ",
    b"HEAD ",
    b"PUT ",
    b"DELETE ",
    b"OPTIONS ",
    b"PATCH ",
    b"CONNECT ",
];

pub fn is_http_start(data: &[u8]) -> bool {
    HTTP_METHODS.iter().any(|m| data.starts_with(m))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Http {
    pub method: String,
    pub target: String,
    pub host: Option<String>,
    pub url: String,
}

fn strip(b: &[u8]) -> &[u8] {
    let ws = |c: &u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c);
    let a = b.iter().position(|c| !ws(c)).unwrap_or(b.len());
    let z = b.iter().rposition(|c| !ws(c)).map_or(a, |i| i + 1);
    &b[a..z.max(a)]
}

fn split_crlf(b: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i] == b'\r' && b[i + 1] == b'\n' {
            out.push(&b[start..i]);
            i += 2;
            start = i;
        } else {
            i += 1;
        }
    }
    out.push(&b[start..]);
    out
}

/// A plain HTTP request: the request line and the Host header only; nothing else of the
/// request is read. None otherwise.
pub fn parse_http_request(data: &[u8]) -> Option<Http> {
    if !is_http_start(data) {
        return None;
    }
    let head = slice(data, 0, 8192);
    let head = match head.windows(4).position(|w| w == b"\r\n\r\n") {
        Some(i) => &head[..i],
        None => head,
    };
    let lines = split_crlf(head);
    // ([A-Z]+) ([\x21-\x7e]{1,2048}) HTTP/1\.[01], the whole line
    let first = strip(lines[0]);
    let sp = first.iter().position(|&c| c == b' ')?;
    let method = &first[..sp];
    if method.is_empty() || !method.iter().all(u8::is_ascii_uppercase) {
        return None;
    }
    let rest = &first[sp + 1..];
    let sp2 = rest.iter().position(|&c| c == b' ')?;
    let target = &rest[..sp2];
    if target.is_empty()
        || target.len() > 2048
        || !target.iter().all(|&c| (0x21..=0x7e).contains(&c))
    {
        return None;
    }
    let ver = &rest[sp2 + 1..];
    if ver != b"HTTP/1.0" && ver != b"HTTP/1.1" {
        return None;
    }
    let mut host = None;
    for ln in &lines[1..] {
        if ln.len() >= 5 && ln[..5].eq_ignore_ascii_case(b"host:") {
            host = Some(cut(&ascii(strip(&ln[5..])), 255));
            break;
        }
    }
    let method = ascii(method);
    let target = ascii(target);
    let url = if target.starts_with("http://") || target.starts_with("https://") {
        target.clone()
    } else if method == "CONNECT" {
        format!("connect://{target}")
    } else {
        let h = host.as_deref().filter(|h| !h.is_empty()).unwrap_or("?");
        format!("http://{h}{target}")
    };
    Some(Http {
        method,
        target: cut(&target, 300),
        host,
        url: cut(&url, 400),
    })
}

// ---------------------------------------------------------------- QUIC (Initial, v1)

const QUIC_V1_SALT: [u8; 20] = [
    0x38, 0x76, 0x2c, 0xf7, 0xf5, 0x59, 0x34, 0xb3, 0x4d, 0x17, 0x9a, 0xe6, 0xa4, 0xc8, 0x0c, 0xad,
    0xcc, 0xbb, 0x7f, 0x0a,
];

fn hmac256(key: &[u8], data: &[u8]) -> [u8; 32] {
    use hmac::{Hmac, KeyInit, Mac};
    let mut m =
        <Hmac<sha2::Sha256> as KeyInit>::new_from_slice(key).expect("HMAC takes any key length");
    m.update(data);
    m.finalize().into_bytes().into()
}

/// HKDF-Expand-Label (RFC 8446) for outputs of one block, as QUIC's Initial keys need.
fn hkdf_label(secret: &[u8], label: &[u8], n: usize) -> Vec<u8> {
    let mut full = b"tls13 ".to_vec();
    full.extend_from_slice(label);
    let mut info = Vec::new();
    info.extend_from_slice(&(n as u16).to_be_bytes());
    info.push(full.len() as u8);
    info.extend_from_slice(&full);
    info.push(0);
    info.push(1);
    hmac256(secret, &info)[..n].to_vec()
}

/// The client's Initial key, IV and header-protection key for a destination connection id.
pub fn quic_keys(dcid: &[u8]) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let prk = hmac256(&QUIC_V1_SALT, dcid);
    let cs = hkdf_label(&prk, b"client in", 32);
    (
        hkdf_label(&cs, b"quic key", 16),
        hkdf_label(&cs, b"quic iv", 12),
        hkdf_label(&cs, b"quic hp", 16),
    )
}

fn varint(b: &[u8], pos: usize) -> Option<(u64, usize)> {
    let first = at(b, pos)?;
    let n = 1usize << (first >> 6);
    let mut v = u64::from(first & 0x3F);
    for i in 1..n {
        v = (v << 8) | u64::from(at(b, pos + i)?);
    }
    Some((v, pos + n))
}

fn aes_block(key: &[u8], block: &[u8]) -> Option<[u8; 16]> {
    use aes::cipher::{Array, BlockCipherEncrypt, KeyInit};
    let c = aes::Aes128::new_from_slice(key).ok()?;
    let mut b: Array<u8, _> = Array::try_from(block).ok()?;
    c.encrypt_block(&mut b);
    Some(b.into())
}

fn aes_gcm_open(key: &[u8], nonce: &[u8], ct: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
    use aes_gcm::aead::{Aead, KeyInit, Nonce, Payload};
    let c = aes_gcm::Aes128Gcm::new_from_slice(key).ok()?;
    let nonce = Nonce::<aes_gcm::Aes128Gcm>::try_from(nonce).ok()?;
    c.decrypt(&nonce, Payload { msg: ct, aad }).ok()
}

/// The UDP payload of a QUIC v1 Initial to the `ClientHello` it carries, or None.
pub fn parse_quic_initial(d: &[u8]) -> Option<Hello> {
    if d.len() < 100 || d[0] & 0xB0 != 0x80 || d[1..5] != [0, 0, 0, 1] {
        return None;
    }
    let dl = d[5] as usize;
    let dcid = slice(d, 6, 6 + dl);
    let mut pos = 6 + dl;
    pos = pos.checked_add(1 + at(d, pos)? as usize)?;
    let (tl, p) = varint(d, pos)?;
    pos = p.checked_add(usize::try_from(tl).ok()?)?;
    let (length, p) = varint(d, pos)?;
    let length = usize::try_from(length).ok()?;
    let (key, iv, hp) = quic_keys(dcid);
    let pn_off = p;
    let sample = slice(d, pn_off + 4, pn_off + 20);
    if sample.len() != 16 {
        return None;
    }
    let mask = aes_block(&hp, sample)?;
    let first = d[0] ^ (mask[0] & 0x0F);
    let pnl = (first & 3) as usize + 1;
    let pn: Vec<u8> = slice(d, pn_off, pn_off + pnl)
        .iter()
        .zip(&mask[1..=pnl])
        .map(|(b, m)| b ^ m)
        .collect();
    let mut hdr = vec![first];
    hdr.extend_from_slice(slice(d, 1, pn_off));
    hdr.extend_from_slice(&pn);
    let mut padded = vec![0u8; 12];
    padded.extend_from_slice(&pn);
    let tail = &padded[padded.len() - 12..];
    let nonce: Vec<u8> = iv.iter().zip(tail).map(|(a, b)| a ^ b).collect();
    let plain = aes_gcm_open(
        &key,
        &nonce,
        slice(d, pn_off + pnl, pn_off.saturating_add(length)),
        &hdr,
    )?;
    let mut pos = 0;
    let mut crypto0: Option<&[u8]> = None;
    while pos < plain.len() {
        let ft = plain[pos];
        pos += 1;
        match ft {
            0 | 1 => {}
            6 => {
                let (off, p) = varint(&plain, pos)?;
                let (ln, p) = varint(&plain, p)?;
                let ln = usize::try_from(ln).unwrap_or(usize::MAX);
                if off == 0 {
                    crypto0 = Some(slice(&plain, p, p.saturating_add(ln)));
                }
                pos = p.saturating_add(ln);
            }
            _ => break,
        }
    }
    parse_client_hello(crypto0?, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dns_name_bytes(n: &str) -> Vec<u8> {
        let mut v = Vec::new();
        for l in n.trim_end_matches('.').split('.') {
            v.push(l.len() as u8);
            v.extend_from_slice(l.as_bytes());
        }
        v.push(0);
        v
    }

    fn dns_msg(
        qname: &str,
        qtype: u16,
        answers: &[(u16, u32, Vec<u8>)],
        qr: bool,
        rcode: u16,
    ) -> Vec<u8> {
        let flags: u16 = if qr { 0x8000 } else { 0 } | 0x0100 | rcode;
        let mut m = Vec::new();
        for x in [0x1234u16, flags, 1, answers.len() as u16, 0, 0] {
            m.extend_from_slice(&x.to_be_bytes());
        }
        m.extend(dns_name_bytes(qname));
        m.extend_from_slice(&qtype.to_be_bytes());
        m.extend_from_slice(&1u16.to_be_bytes());
        for (rt, ttl, rd) in answers {
            m.extend_from_slice(&[0xc0, 0x0c]);
            m.extend_from_slice(&rt.to_be_bytes());
            m.extend_from_slice(&1u16.to_be_bytes());
            m.extend_from_slice(&ttl.to_be_bytes());
            m.extend_from_slice(&(rd.len() as u16).to_be_bytes());
            m.extend_from_slice(rd);
        }
        m
    }

    #[test]
    fn dns_a_cname() {
        let m = dns_msg(
            "www.example.org",
            1,
            &[
                (5, 300, dns_name_bytes("cdn.example.org")),
                (1, 60, vec![93, 184, 216, 34]),
            ],
            true,
            0,
        );
        let r = parse_dns(&m).unwrap();
        assert!(r.qr);
        assert_eq!(r.questions, vec![("www.example.org".into(), "A".into())]);
        assert_eq!(r.answers[0].data, "cdn.example.org");
        assert_eq!(r.answers[1].data, "93.184.216.34");
        assert_eq!(r.answers[1].ttl, 60);
    }

    #[test]
    fn dns_pointer_loop_and_huge() {
        let mut lp = Vec::new();
        for x in [1u16, 0, 1, 0, 0, 0] {
            lp.extend_from_slice(&x.to_be_bytes());
        }
        lp.extend_from_slice(&[0xc0, 0x0c, 0, 1, 0, 1]);
        assert!(parse_dns(&lp).is_none());
        assert!(parse_dns(&[0xff; 300]).is_none());
        let m = dns_msg("example.org", 1, &[(1, 60, vec![1, 2, 3, 4])], true, 0);
        for n in 0..m.len() {
            let _ = parse_dns(&m[..n]);
        }
    }

    #[test]
    fn http_request_and_rejects() {
        let r = parse_http_request(
            b"GET /nm?x=1 HTTP/1.1\r\nHost: network-test.debian.org\r\nCookie: S=1\r\n\r\n",
        )
        .unwrap();
        assert_eq!(r.url, "http://network-test.debian.org/nm?x=1");
        assert_eq!(
            parse_http_request(b"CONNECT a.b:443 HTTP/1.1\r\n\r\n")
                .unwrap()
                .url,
            "connect://a.b:443"
        );
        for x in [
            &b""[..],
            b"\x16\x03\x01",
            b"GET",
            b"GET / FTP/1\r\n",
            b"GET \xff\xfe HTTP/1.1\r\n",
            b"HELLO / HTTP/1.1\r\n",
        ] {
            assert!(parse_http_request(x).is_none());
        }
    }

    #[test]
    fn raw_ip_is_the_frame_without_its_ethernet_header() {
        let m = dns_msg("example.org", 1, &[], false, 0);
        let mut udp = Vec::new();
        for x in [40000u16, 53, 8 + m.len() as u16, 0] {
            udp.extend_from_slice(&x.to_be_bytes());
        }
        udp.extend(&m);
        let mut ip = vec![
            0x45, 0, 0, 0, 0, 1, 0, 0, 64, 17, 0, 0, 100, 101, 1, 2, 100, 100, 100, 100,
        ];
        ip[2..4].copy_from_slice(&((20 + udp.len()) as u16).to_be_bytes());
        ip.extend(udp);
        let mut eth = vec![0u8; 12];
        eth.extend_from_slice(&[8, 0]);
        eth.extend(&ip);
        let (a, b) = (parse_raw_ip(&ip).unwrap(), parse_packet(&eth).unwrap());
        assert_eq!(
            (a.src.as_str(), a.dst.as_str(), a.dport),
            ("100.101.1.2", "100.100.100.100", Some(53))
        );
        assert_eq!((a.payload, a.sport), (b.payload, b.sport));
        assert!(parse_raw_ip(&eth).is_none());
        assert!(parse_raw_ip(&[]).is_none());
    }

    #[test]
    fn garbage_never_panics() {
        // xorshift: a fixed sequence, no crate needed
        let mut s: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        for _ in 0..20000 {
            let n = (next() % 1400) as usize;
            let mut b: Vec<u8> = (0..n).map(|_| next() as u8).collect();
            if b.len() > 14 && next() % 10 < 7 {
                b[12..14].copy_from_slice(if next() % 2 == 0 {
                    &[8, 0]
                } else {
                    &[0x86, 0xdd]
                });
            }
            let _ = parse_packet(&b);
            let _ = parse_raw_ip(&b);
            let _ = parse_dns(&b);
            let _ = parse_client_hello(&b, true);
            let _ = parse_client_hello(&b, false);
            let _ = parse_http_request(&b);
            if b.len() > 5 {
                b[0] = 0xc0;
                b[1..5].copy_from_slice(&[0, 0, 0, 1]);
            }
            let _ = parse_quic_initial(&b);
        }
    }
}
