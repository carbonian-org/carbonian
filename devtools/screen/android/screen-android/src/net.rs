//! The Dell talks to this app in lines, over either transport: TCP (the device listens: 7710 the picture, 7711 control and touch; for development) or
//! the USB accessory (aoa.rs: one stream of channel frames, no network):
//!   hello                  -> hello ID MODEL WxH DPI ORIENTATION codecs=h264,hevc caps=screen,info   (the window's size now; what it decodes; what it can do)
//!   info                   -> key value lines: manufacturer, model, android, abi, ram_mb, display, battery, one sensor and one camera per line
//!   codec h264|hevc        what the picture will be (the Dell chose among the codecs above and its encoders)
//!   size WxH               the picture's size (the next picture decodes that)
//!   fit contain|cover|stretch
//!   touch on|off           the touches come back on this connection: `t ACTION ID X Y` (down|move|up|cancel, 0..1 of the window)
//!   get                    fit, size
//! Every answer ends with a line `end`.
use crate::state::{self, Shared};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::Ordering;

pub fn spawn() {
    std::thread::Builder::new().name("scr-control".into()).spawn(|| control(state::get())).ok();
    std::thread::Builder::new().name("scr-video".into()).spawn(|| video(state::get())).ok();
}

/// One line of the control protocol: the answer (ending with `end`), and whether the Dell asked to close. `touch` makes the writer the touches go to.
pub fn handle_line(sh: &Shared, line: &str, touch: &dyn Fn() -> Option<Box<dyn Write + Send>>) -> (String, bool) {
    let t: Vec<&str> = line.split_whitespace().collect();
    let (ww, wh) = (sh.win_w.load(Ordering::Relaxed), sh.win_h.load(Ordering::Relaxed));
    let mut out = String::new();
    match t.as_slice() {
        [] => return (String::new(), false),
        ["hello"] => out.push_str(&format!(
            "hello {} {} {}x{} 0 {} codecs={} caps=screen,info\n",
            sh.id,
            state::model(),
            ww,
            wh,
            if ww >= wh { "landscape" } else { "portrait" },
            sh.codecs.get_or_init(crate::decoder::probe)
        )),
        ["info"] => out.push_str(&crate::info::lines(sh)),
        ["codec", v] => match *v {
            "h264" => {
                sh.codec.store(0, Ordering::Relaxed);
                out.push_str("ok\n");
            }
            "hevc" => {
                sh.codec.store(1, Ordering::Relaxed);
                out.push_str("ok\n");
            }
            _ => out.push_str("error codec h264|hevc\n"),
        },
        ["size", v] => match v.split_once('x').and_then(|(a, b)| Some((a.parse::<i32>().ok()?, b.parse::<i32>().ok()?))) {
            Some((a, b)) if a > 15 && b > 15 && a <= 8192 && b <= 8192 => {
                sh.vid_w.store(a, Ordering::Relaxed);
                sh.vid_h.store(b, Ordering::Relaxed);
                out.push_str("ok\n");
            }
            _ => out.push_str("error size WxH\n"),
        },
        ["fit", v] => {
            let f = match *v {
                "contain" => 0,
                "cover" => 1,
                "stretch" => 2,
                _ => -1,
            };
            if f >= 0 {
                sh.fit.store(f, Ordering::Relaxed);
                out.push_str("ok\n");
            } else {
                out.push_str("error fit contain|cover|stretch\n");
            }
        }
        ["touch", "on"] => {
            *sh.touch.lock().unwrap() = touch();
            out.push_str("ok\n");
        }
        ["touch", "off"] => {
            *sh.touch.lock().unwrap() = None;
            out.push_str("ok\n");
        }
        ["get"] => out.push_str(&format!(
            "fit {}\nsize {}x{}\n",
            ["contain", "cover", "stretch"][sh.fit.load(Ordering::Relaxed).clamp(0, 2) as usize],
            sh.vid_w.load(Ordering::Relaxed),
            sh.vid_h.load(Ordering::Relaxed)
        )),
        ["quit"] => return (String::new(), true),
        _ => out.push_str(&format!("error {}\n", line)),
    }
    out.push_str("end\n");
    (out, false)
}

fn control(sh: &'static Shared) {
    let Ok(l) = TcpListener::bind("0.0.0.0:7711") else {
        state::log("cannot listen on 7711");
        return;
    };
    for c in l.incoming().flatten() {
        let _ = c.set_nodelay(true);
        let Ok(mut w) = c.try_clone() else { continue };
        let tw = c.try_clone().ok();
        let make = move || tw.as_ref().and_then(|s| s.try_clone().ok()).map(|s| Box::new(s) as Box<dyn Write + Send>);
        for line in BufReader::new(c).lines().map_while(Result::ok) {
            let (out, quit) = handle_line(sh, &line, &make);
            if quit || w.write_all(out.as_bytes()).is_err() {
                break;
            }
        }
        *sh.touch.lock().unwrap() = None;
    }
}

fn video(sh: &'static Shared) {
    let Ok(l) = TcpListener::bind("0.0.0.0:7710") else {
        state::log("cannot listen on 7710");
        return;
    };
    for c in l.incoming().flatten() {
        let _ = c.set_nodelay(true);
        crate::decoder::run(sh, c);
    }
}

/// A touch to the Dell, if it asked for them.
pub fn send_touch(sh: &Shared, action: &str, id: i32, x: f32, y: f32) {
    let mut g = sh.touch.lock().unwrap();
    if let Some(s) = g.as_mut() {
        if s.write_all(format!("t {} {} {:.4} {:.4}\n", action, id, x, y).as_bytes()).is_err() {
            *g = None;
        }
    }
}
