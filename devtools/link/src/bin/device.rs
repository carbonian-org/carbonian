//! carbonian-device: the devices on the cable, from the command line (docs/link.md).
//!
//!   carbonian-device list                the devices that are up
//!   carbonian-device info ID             what the device says about itself (model, display, battery, sensors, cameras)
//!   carbonian-device watch               a line when a device comes (up) or goes (down)
//!   carbonian-device ctl ID LINE...      one line of the control protocol, the answer printed
//!   carbonian-device events ID [WORD...] the lines the device says on its own (t touch, k key, s sensor, b battery)
//!   carbonian-device sensors ID          the names of its sensors
//!   carbonian-device sensor ID NAME [HZ] a sensor's samples (10 Hz by default), switched on for as long as this runs
//!   carbonian-device keys ID             its buttons, as they are pressed
//!   carbonian-device battery ID          its battery now and when it changes
//!   carbonian-device camera ID [CAMERA] [FPS]   its camera's H.264 video (Annex B) on the standard output (`| mpv -`, `> cam.h264`) until Ctrl-C; the camera goes off when this ends
//!   carbonian-device torch ID [CAMERA] [SECONDS]   its flash on (the back camera, 0, by default) until Ctrl-C or SECONDS; off when this ends
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;

fn socket() -> String {
    std::env::var("CARBONIAN_LINK_SOCK").unwrap_or_else(|_| format!("{}/carbonian/link.sock", std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into())))
}

fn talk(request: &str, until_end: bool) -> i32 {
    let Ok(mut s) = UnixStream::connect(socket()) else {
        eprintln!("carbonian-device: carbonian-linkd is not running (systemctl --user start carbonian-link)");
        return 1;
    };
    let _ = s.write_all(format!("{request}\n").as_bytes());
    let mut code = 0;
    for line in BufReader::new(s).lines().map_while(Result::ok) {
        if until_end && line == "end" {
            break;
        }
        if line.starts_with("error ") {
            code = 1;
        }
        if writeln!(std::io::stdout(), "{line}").is_err() {
            break; // the reader of our output is gone (head): not an error
        }
    }
    code
}

/// A camera's video: the units of the device's H.264 encoder as an Annex B stream on the standard output (the parameter sets first, then the units).
fn camera(id: &str, cam: &str, fps: &str) -> i32 {
    use std::io::Read;
    let Ok(mut s) = UnixStream::connect(socket()) else {
        eprintln!("carbonian-device: carbonian-linkd is not running");
        return 1;
    };
    let _ = s.write_all(format!("stream {id} camera {cam} {fps}\n").as_bytes());
    let mut first = Vec::new();
    let mut b = [0u8; 1];
    while s.read(&mut b).unwrap_or(0) == 1 && b[0] != b'\n' {
        first.push(b[0]);
    }
    if first != b"ok" {
        eprintln!("{}", String::from_utf8_lossy(&first));
        return 1;
    }
    let mut out = std::io::stdout().lock();
    loop {
        let mut len = [0u8; 4];
        if s.read_exact(&mut len).is_err() {
            return 0;
        }
        let mut f = vec![0u8; u32::from_be_bytes(len) as usize];
        if s.read_exact(&mut f).is_err() || f.len() < 9 {
            return 0;
        }
        if out.write_all(&f[9..]).is_err() || out.flush().is_err() {
            return 0; // whoever reads the video left: the connection ends, the camera goes off
        }
    }
}

/// The flash, held on for as long as this runs (the daemon switches it off when the connection ends, whatever ends it).
fn torch(id: &str, cam: &str, secs: Option<u64>) -> i32 {
    let Ok(mut s) = UnixStream::connect(socket()) else {
        eprintln!("carbonian-device: carbonian-linkd is not running");
        return 1;
    };
    let _ = s.write_all(format!("stream {id} torch {cam}\n").as_bytes());
    let mut r = BufReader::new(s.try_clone().unwrap());
    let mut first = String::new();
    let _ = r.read_line(&mut first);
    if first.trim() != "ok" {
        println!("{}", first.trim());
        return 1;
    }
    match secs {
        Some(n) => {
            println!("torch of camera {cam} on for {n} s");
            std::thread::sleep(std::time::Duration::from_secs(n));
        }
        None => {
            println!("torch of camera {cam} on: Ctrl-C to turn it off");
            let _ = r.read_line(&mut first); // until the daemon closes it, or we are interrupted (the connection ends, the flash goes off)
        }
    }
    0
}

/// The sensors' names, from `info`.
fn sensors(id: &str) -> i32 {
    let Ok(mut s) = UnixStream::connect(socket()) else {
        eprintln!("carbonian-device: carbonian-linkd is not running");
        return 1;
    };
    let _ = s.write_all(format!("ctl {id} info\n").as_bytes());
    for line in BufReader::new(s).lines().map_while(Result::ok) {
        if line == "end" {
            break;
        }
        if let Some(rest) = line.strip_prefix("sensor ") {
            println!("{}", rest.split_whitespace().next().unwrap_or(""));
        } else if line.starts_with("error ") {
            println!("{line}");
            return 1;
        }
    }
    0
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().map(String::as_str) == Some("--version") {
        println!("carbonian-device {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let code = match a.first().map(String::as_str) {
        Some("list") => talk("list", true),
        Some("watch") => talk("watch", false),
        Some("info") if a.len() == 2 => talk(&format!("ctl {} info", a[1]), true),
        Some("ctl") if a.len() >= 3 => talk(&format!("ctl {} {}", a[1], a[2..].join(" ")), true),
        Some("sensors") if a.len() == 2 => sensors(&a[1]),
        Some("sensor") if a.len() >= 3 => talk(&format!("stream {} sensor {} {}", a[1], a[2], a.get(3).map(String::as_str).unwrap_or("10")), false),
        Some("camera") if a.len() >= 2 => camera(&a[1], a.get(2).map(String::as_str).unwrap_or("0"), a.get(3).map(String::as_str).unwrap_or("15")),
        Some("torch") if a.len() >= 2 => torch(&a[1], a.get(2).map(String::as_str).unwrap_or("0"), a.get(3).and_then(|s| s.parse().ok())),
        Some("keys") if a.len() == 2 => talk(&format!("stream {} keys", a[1]), false),
        Some("battery") if a.len() == 2 => talk(&format!("stream {} battery", a[1]), false),
        Some("events") if a.len() >= 2 => talk(&format!("events {}", a[1..].join(" ")), false),
        _ => {
            eprintln!("usage: carbonian-device list | info ID | watch | ctl ID LINE... | events ID [WORD...] | sensors ID | sensor ID NAME [HZ] | keys ID | battery ID | torch ID [CAMERA] [SECONDS] | camera ID [CAMERA] [FPS]");
            2
        }
    };
    std::process::exit(code);
}
