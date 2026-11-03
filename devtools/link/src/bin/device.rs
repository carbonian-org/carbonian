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
        Some("keys") if a.len() == 2 => talk(&format!("stream {} keys", a[1]), false),
        Some("battery") if a.len() == 2 => talk(&format!("stream {} battery", a[1]), false),
        Some("events") if a.len() >= 2 => talk(&format!("events {}", a[1..].join(" ")), false),
        _ => {
            eprintln!("usage: carbonian-device list | info ID | watch | ctl ID LINE... | events ID [WORD...] | sensors ID | sensor ID NAME [HZ] | keys ID | battery ID");
            2
        }
    };
    std::process::exit(code);
}
