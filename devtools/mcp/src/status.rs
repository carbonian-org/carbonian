// system_status: what the machine is and how it is now, from /proc, /sys and statvfs (no program run)
use std::fmt::Write as _;
use std::fs;

fn read(p: &str) -> String {
    fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn os_name() -> String {
    read("/etc/os-release")
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|v| v.trim_matches('"').to_string())
        .unwrap_or_default()
}

fn kib(meminfo: &str, key: &str) -> u64 {
    meminfo
        .lines()
        .find_map(|l| l.strip_prefix(key))
        .and_then(|v| v.trim().trim_end_matches("kB").trim().parse().ok())
        .unwrap_or(0)
}

fn gib(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / f64::from(1u32 << 30))
}

fn disk(path: &str) -> Option<(u64, u64)> {
    let c = std::ffi::CString::new(path).ok()?;
    // SAFETY: c is a valid C string and st a zeroed out-parameter statvfs fills
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &raw mut st) } != 0 {
        return None;
    }
    #[allow(clippy::useless_conversion)]   // u32 fields on some 32-bit ports
    let frsize = u64::from(st.f_frsize);
    #[allow(clippy::useless_conversion)]
    let (blocks, avail) = (u64::from(st.f_blocks), u64::from(st.f_bavail));
    Some((blocks * frsize, avail * frsize))
}

fn uptime() -> String {
    let secs: f64 = read("/proc/uptime").split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let m = (secs / 60.0) as u64;
    let (d, h, m) = (m / 1440, m / 60 % 24, m % 60);
    if d > 0 { format!("{d} d {h} h {m} min") } else { format!("{h} h {m} min") }
}

pub fn report() -> String {
    let mut o = String::new();
    let _ = writeln!(o, "machine: {}", read("/proc/sys/kernel/hostname"));
    let _ = writeln!(o, "system: {}", os_name());
    let _ = writeln!(o, "kernel: {}", read("/proc/sys/kernel/osrelease"));
    let _ = writeln!(o, "uptime: {}", uptime());
    let load: Vec<String> = read("/proc/loadavg").split_whitespace().take(3).map(String::from).collect();
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let _ = writeln!(o, "load: {} ({cpus} CPUs)", load.join(" "));
    let mem = read("/proc/meminfo");
    let (total, avail) = (kib(&mem, "MemTotal:") * 1024, kib(&mem, "MemAvailable:") * 1024);
    let _ = writeln!(o, "memory: {} free of {}", gib(avail), gib(total));
    if let Ok(dir) = fs::read_dir("/sys/class/power_supply") {
        for e in dir.flatten() {
            let p = e.path();
            let get = |f: &str| read(&p.join(f).to_string_lossy());
            if get("type") == "Battery" {
                let _ = writeln!(o, "battery {}: {}% {}", e.file_name().to_string_lossy(), get("capacity"), get("status").to_lowercase());
            }
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    for p in ["/", home.as_str()] {
        if let Some((size, free)) = disk(p) {
            let _ = writeln!(o, "disk {p}: {} free of {}", gib(free), gib(size));
        }
    }
    o.trim_end().to_string()
}
