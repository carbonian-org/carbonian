//! The three ports (the phone listens, the Dell connects): 7701 head tracking (and the driver's 'RCTR'), 7702 the picture,
//! 7703 the settings (a line each: set KEY VALUE, get, save, recenter, clock (CLOCK_MONOTONIC ns), offset NS, stats, inflight N, quit; every answer ends with a line 'end').
use crate::params::KEYS;
use crate::state::{self, Shared};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};

pub fn spawn() {
    std::thread::Builder::new().name("hmd-track".into()).spawn(|| tracking(state::get())).ok();
    std::thread::Builder::new().name("hmd-control".into()).spawn(|| control(state::get())).ok();
    std::thread::Builder::new().name("hmd-video".into()).spawn(|| video(state::get())).ok();
}

fn tracking(sh: &'static Shared) {
    let Ok(l) = TcpListener::bind("0.0.0.0:7701") else {
        state::log("cannot listen on 7701");
        return;
    };
    for c in l.incoming().flatten() {
        let _ = c.set_nodelay(true);
        if let Ok(rc) = c.try_clone() {
            std::thread::spawn(move || read_driver(sh, rc));
        }
        state::log("tracking: the Dell connected");
        *sh.tracking.lock().unwrap() = Some(c);
    }
}

/// 'RCTR' and x y z w (big endian floats): the yaw the driver took off at the first packet.
fn read_driver(sh: &'static Shared, mut c: TcpStream) {
    let mut b = [0u8; 20];
    while c.read_exact(&mut b).is_ok() {
        if u32::from_be_bytes([b[0], b[1], b[2], b[3]]) == 0x52435452 {
            let mut r = [0.0f64; 4];
            for i in 0..4 {
                r[i] = f32::from_be_bytes([b[4 + i * 4], b[5 + i * 4], b[6 + i * 4], b[7 + i * 4]]) as f64;
            }
            *sh.r.lock().unwrap() = r;
        }
    }
}

fn control(sh: &'static Shared) {
    let Ok(l) = TcpListener::bind("0.0.0.0:7703") else {
        state::log("cannot listen on 7703");
        return;
    };
    for c in l.incoming().flatten() {
        let Ok(mut w) = c.try_clone() else { continue };
        for line in BufReader::new(c).lines().map_while(Result::ok) {
            let t: Vec<&str> = line.split_whitespace().collect();
            let mut out = String::new();
            match t.as_slice() {
                ["set", k, v] => match v.parse::<f32>() {
                    Ok(v) => {
                        if sh.params.lock().unwrap().set(k, v) {
                            out.push_str("ok\n");
                        } else {
                            out.push_str(&format!("error unknown setting {}\n", k));
                        }
                    }
                    Err(_) => out.push_str(&format!("error not a number: {}\n", v)),
                },
                ["get"] => {
                    let p = *sh.params.lock().unwrap();
                    for k in KEYS {
                        out.push_str(&format!("{} {}\n", k, p.get(k).unwrap_or(0.0)));
                    }
                }
                ["save"] => {
                    sh.params.lock().unwrap().save(&format!("{}/params.txt", sh.data_path));
                    out.push_str("ok\n");
                }
                ["clock"] => out.push_str(&format!("clock {}\n", crate::ffi::monotonic_ns())),
                ["offset", v] => match v.parse::<i64>() {
                    Ok(v) => {
                        state::CLOCK_OFFSET.store(v, std::sync::atomic::Ordering::Relaxed);
                        state::OFFSET_SET.store(true, std::sync::atomic::Ordering::Relaxed);
                        out.push_str("ok\n");
                    }
                    Err(_) => out.push_str("error not a number\n"),
                },
                ["inflight", v] => match v.parse::<i32>() {
                    Ok(v) if (1..=6).contains(&v) => {
                        state::MAX_INFLIGHT.store(v, std::sync::atomic::Ordering::Relaxed);
                        out.push_str("ok\n");
                    }
                    _ => out.push_str("error 1 to 6\n"),
                },
                ["stats"] => out.push_str(&state::LAST_REPORT.lock().unwrap()),
                ["recenter"] => {
                    // the Dell's driver takes the yaw off at the first packet of a connection: a new connection is a recentring
                    if let Some(s) = sh.tracking.lock().unwrap().take() {
                        let _ = s.shutdown(std::net::Shutdown::Both);
                    }
                    state::log("recenter: the tracking connection dropped");
                    out.push_str("ok\n");
                }
                ["quit"] => break,
                _ => out.push_str(&format!("error {}\n", line)),
            }
            out.push_str("end\n");
            if w.write_all(out.as_bytes()).is_err() {
                break;
            }
        }
    }
}

fn video(sh: &'static Shared) {
    let Ok(l) = TcpListener::bind("0.0.0.0:7702") else {
        state::log("cannot listen on 7702");
        return;
    };
    for c in l.incoming().flatten() {
        let _ = c.set_nodelay(true);
        crate::decoder::run(sh, c);
        sh.video_on.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}
