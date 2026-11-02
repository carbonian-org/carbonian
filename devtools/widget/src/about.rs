//! "About this computer", as a card and not a table: a small crystal with the system's name and versions, then the
//! machine in a few lines of prose (the model, the chip, the graphics, the kernel), the network, and whether updates
//! wait. Every 30 s while shown.

use crate::common::{first, run, Painter, Panel, A, B, D, R, WARN};
use std::time::{Duration, Instant};

const CRYSTAL: [&str; 4] = ["   ╱╲   ", "  ╱ ◆╲  ", "  ╲  ╱  ", "   ╲╱   "];

fn clean_chip(name: &str) -> String {
    let mut s = name.to_string();
    for w in ["(R)", "(TM)", "(tm)", "(r)"] {
        s = s.replace(w, "");
    }
    if let Some(i) = s.find(" @") {
        s.truncate(i);
    }
    s.split_whitespace().filter(|w| !matches!(*w, "Intel" | "Core" | "CPU" | "Processor")).collect::<Vec<_>>().join(" ")
}

/// What an upgrade would install (apt-get's simulation, as carbonian-sync upgrades) and what apt keeps back; asked every
/// ten minutes (apt is not quick).
#[derive(Debug, Default)]
struct Updates {
    at: Option<Instant>,
    n: Option<usize>,
    held: usize,
}

impl Updates {
    fn look(&mut self) {
        if self.at.is_some_and(|t| t.elapsed() < Duration::from_secs(600)) {
            return;
        }
        let sim = run("apt-get", &["-s", "-q", "-o", "Debug::NoLocking=1", "upgrade", "--with-new-pkgs"], 20, None);
        let new: std::collections::HashSet<String> =
            sim.lines().filter(|l| l.starts_with("Inst ")).filter_map(|l| l.split_whitespace().nth(1).map(String::from)).collect();
        let listed = run("apt", &["list", "--upgradable"], 20, None);
        let up: std::collections::HashSet<String> =
            listed.lines().filter(|l| l.contains('/')).filter_map(|l| l.split('/').next().map(String::from)).collect();
        self.n = (!sim.is_empty()).then_some(new.len());
        self.held = up.difference(&new).count();
        self.at = Some(Instant::now());
    }
}

fn draw(p: &mut Painter, full: bool, upd: &mut Updates) {
    let (_, rows) = crate::common::size((60, 15));
    let pkg = |name: &str| run("dpkg-query", &["-W", "-f=${Version}", name], 4, None);
    let model = {
        let m = first("/sys/class/dmi/id/product_name");
        if m.is_empty() { first("/proc/device-tree/model").trim_matches('\0').to_string() } else { m }
    };
    let cpuinfo = first("/proc/cpuinfo");
    let chip = cpuinfo.lines().find(|l| l.starts_with("model name")).and_then(|l| l.split_once(':')).map(|(_, v)| clean_chip(v));
    let chip = chip.unwrap_or_else(|| first("/proc/device-tree/model"));
    let threads = std::thread::available_parallelism().map_or(0, std::num::NonZero::get);
    let mem = first("/proc/meminfo")
        .lines()
        .find(|l| l.starts_with("MemTotal"))
        .and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok())
        .map_or(0.0, |k| k / 1024.0 / 1024.0);
    let gpu = run("nvidia-smi", &["--query-gpu=name,driver_version", "--format=csv,noheader"], 4, None);
    let gpu = (!gpu.is_empty()).then(|| {
        let (name, drv) = gpu.split_once(',').unwrap_or((&gpu, ""));
        let name = name.trim().replace("NVIDIA ", "").replace("GeForce ", "");
        format!("{name} · NVIDIA {}", drv.trim().split('.').next().unwrap_or(""))
    });
    let kernel = run("uname", &["-r"], 4, None);
    let s = first("/proc/uptime").split_whitespace().next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) as u64;
    let (d, h, mi) = (s / 86400, s % 86400 / 3600, s % 3600 / 60);
    let up = format!("{}{}{mi} min", if d > 0 { format!("{d}d ") } else { String::new() }, if h > 0 { format!("{h}h ") } else { String::new() });
    let pkgs = run("dpkg-query", &["-f", ".\n", "-W"], 8, None).lines().count();
    let shell = pkg("carbonian-shell");
    let theme = pkg("carbonian-theme").rsplit("carbonian").next().unwrap_or("").to_string();
    let debian = first("/etc/debian_version");
    // the network: the first connected Wi-Fi or Ethernet, and the first address
    let mut conn = String::new();
    for line in run("nmcli", &["-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device"], 4, None).lines() {
        let f: Vec<&str> = line.splitn(4, ':').collect();
        if f.len() == 4 && f[2].starts_with("connected") && matches!(f[1], "wifi" | "ethernet") && !f[3].is_empty() {
            conn = f[3].replace("\\:", ":");
            break;
        }
    }
    let ip = run("hostname", &["-I"], 4, None).split_whitespace().next().unwrap_or("").to_string();
    upd.look();
    let sep = format!(" {D}·{R} ");
    let head = [
        format!("{A}{B}Carbonian 13{R}"),
        format!("{D}Debian {}{sep}shell {shell}{sep}theme {theme}{R}", debian.split('.').next().unwrap_or("")),
        model,
        format!("{D}up {up}{sep}{pkgs} packages{R}"),
    ];
    let mut lines = vec![String::new()];
    for i in 0..4 {
        lines.push(format!("  {A}{}{R}  {}", CRYSTAL[i], head[i]));
    }
    lines.push(String::new());
    lines.push(format!("  {chip}{sep}{threads} threads{sep}{mem:.1} GiB"));
    if let Some(g) = gpu {
        lines.push(format!("  {g}"));
    }
    lines.push(format!("  {D}Linux {kernel}{R}"));
    lines.push(String::new());
    let net: Vec<&str> = [conn.as_str(), ip.as_str()].into_iter().filter(|x| !x.is_empty()).collect();
    if !net.is_empty() {
        lines.push(format!("  {}", net.join(&sep)));
    }
    if let Some(n) = upd.n {
        let held = if upd.held > 0 { format!("{sep}{D}{} held back{R}", upd.held) } else { String::new() };
        let main = if n == 0 { format!("  {A}up to date{R}") } else { format!("  {WARN}{n} update{} waiting{R}", if n == 1 { "" } else { "s" }) };
        lines.push(main + &held);
    }
    lines.truncate(rows);
    p.paint(&lines, full);
}

pub fn main(once: bool) {
    let mut panel = Panel::new("widgets");
    let mut p = Painter::default();
    let mut upd = Updates::default();
    loop {
        if once || panel.shown() {
            let full = panel.take_resized();
            draw(&mut p, full, &mut upd);
        }
        if once {
            return;
        }
        panel.wait(30.0, false);
    }
}
