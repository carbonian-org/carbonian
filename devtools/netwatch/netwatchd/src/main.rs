//! carbonian-netwatchd: watches what leaves this machine and writes a local log.
//!
//! It only observes: `AF_PACKET` capture sockets (read only) and a local control socket.
//! It opens no connection, changes no firewall, resolver or interface, and never reads
//! packet payloads beyond the DNS message, the TLS server name, the HTTP request line and
//! Host header, and a QUIC Initial's server name. See carbonian-netwatchd(8).

mod conf;
mod json;
mod monitor;
mod parse;
mod procfs;
mod sys;
#[cfg(test)]
mod vectors;

use std::collections::{BTreeMap, HashMap};
use std::os::fd::AsRawFd;
use std::panic::{self, AssertUnwindSafe};
use std::process::ExitCode;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use json::Json;
use monitor::{Monitor, Shared, now};
use sys::PacketSocket;

const VERSION: i64 = 2;

/// Where the last caught panic happened (<file:line>), for the `error` event; never data.
static PANIC_AT: Mutex<Option<String>> = Mutex::new(None);

fn open_sockets(cfg: &conf::Conf) -> std::io::Result<BTreeMap<String, PacketSocket>> {
    let mut socks = BTreeMap::new();
    if cfg.interfaces == ["all"] {
        socks.insert("*".to_string(), PacketSocket::open(None, 8 << 20)?);
        return Ok(socks);
    }
    let mut names: Vec<String> = cfg
        .interfaces
        .iter()
        .filter(|n| sys::if_index(n).is_ok())
        .cloned()
        .collect();
    if cfg.loopback && !names.iter().any(|n| n == "lo") {
        names.push("lo".into());
    }
    for n in names {
        let s = PacketSocket::open(Some(&n), 4 << 20)?;
        socks.insert(n, s);
    }
    Ok(socks)
}

fn run() -> std::io::Result<()> {
    let cfg = conf::load();
    let shared = Arc::new(Shared::new(
        monitor::Writer::new(&cfg.log_dir)?,
        cfg.interfaces.clone(),
    ));
    let mut mon = Monitor::new(Arc::clone(&shared));
    let mut socks = open_sockets(&cfg)?;
    sys::catch_stop_signals();
    panic::set_hook(Box::new(|info| {
        let at = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()));
        *PANIC_AT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = at;
    }));

    let mut ev = Json::obj();
    ev.set("ev", "start")
        .set("pid", std::process::id())
        .set("interfaces", cfg.interfaces.clone())
        .set("loopback", cfg.loopback)
        .set("quic_sni", true)
        .set("version", VERSION)
        .set("impl", "rust");
    shared.emit(ev);
    shared.purge(cfg.keep);

    let ctl_shared = Arc::clone(&shared);
    let ctl = std::thread::Builder::new()
        .name("control".into())
        .spawn(move || {
            if let Err(e) = monitor::control_server(&ctl_shared, monitor::SOCK_PATH) {
                eprintln!("carbonian-netwatchd: control socket: {e}");
            }
        })?;
    if panic::catch_unwind(AssertUnwindSafe(|| mon.snapshot())).is_err() {
        shared.count.errors.fetch_add(1, Ordering::Relaxed);
    }

    let mut buf = vec![0u8; 65535];
    let mut ifnames: HashMap<i32, String> = HashMap::new();
    let (mut last_tidy, mut last_stats, mut last_purge, mut last_scan) =
        (now(), now(), now(), now());
    while !sys::stopping() {
        let list: Vec<&PacketSocket> = socks.values().collect();
        let fds: Vec<_> = list.iter().map(|s| s.as_raw_fd()).collect();
        for i in sys::poll_read(&fds, 1000)? {
            let s = list[i];
            for _ in 0..512 {
                let (n, index, pkttype, raw_ip) = match s.recv(&mut buf) {
                    Ok(Some(x)) => x,
                    Ok(None) => break,
                    Err(e) if e.raw_os_error() == Some(libc::ENETDOWN) => break,
                    Err(e) => return Err(e),
                };
                let ifname = if let Some(n) = ifnames.get(&index) {
                    n.clone()
                } else {
                    let name = sys::if_name(index).unwrap_or_else(|| index.to_string());
                    ifnames.insert(index, name.clone());
                    name
                };
                if !cfg.loopback && ifname == "lo" {
                    continue;
                }
                let frame = &buf[..n];
                // A bad packet must never stop the monitor.
                if panic::catch_unwind(AssertUnwindSafe(|| {
                    mon.handle(frame, &ifname, pkttype, raw_ip);
                }))
                .is_err()
                {
                    shared.count.errors.fetch_add(1, Ordering::Relaxed);
                    if now() - mon.err_t > 60.0 {
                        mon.err_t = now();
                        let at = PANIC_AT
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .take();
                        let mut ev = Json::obj();
                        ev.set("ev", "error")
                            .set("kind", "panic")
                            .set("where", "packet")
                            .set("at", at);
                        shared.emit(ev);
                    }
                }
            }
        }
        let t = now();
        if t - last_tidy > 30.0 {
            last_tidy = t;
            mon.tidy();
        }
        if t - last_stats > 300.0 {
            last_stats = t;
            mon.stats(socks.values().map(PacketSocket::drops).sum());
        }
        if t - last_purge > 86400.0 {
            last_purge = t;
            shared.purge(cfg.keep);
        }
        if t - last_scan > 15.0 {
            last_scan = t;
            ifnames.clear(); // interfaces come, go and get renamed
            if cfg.interfaces != ["all"] {
                for n in &cfg.interfaces {
                    if !socks.contains_key(n)
                        && sys::if_index(n).is_ok()
                        && let Ok(s) = PacketSocket::open(Some(n), 4 << 20)
                    {
                        socks.insert(n.clone(), s);
                    }
                }
            }
        }
    }
    mon.stats(socks.values().map(PacketSocket::drops).sum());
    let mut ev = Json::obj();
    ev.set("ev", "stop").set("pid", std::process::id());
    shared.emit(ev);
    let _ = ctl.join();
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("carbonian-netwatchd: {e}");
            ExitCode::FAILURE
        }
    }
}
