//! The Dell talks to this app in lines, over either transport: TCP (the device listens: 7710 the picture, 7711 control and touch; for development) or
//! the USB accessory (aoa.rs: one stream of channel frames, no network):
//!   hello                  -> hello ID MODEL WxH DPI ORIENTATION codecs=h264,hevc caps=screen,info   (the window's size now; what it decodes; what it can do)
//!   info                   -> key value lines: manufacturer, model, android, abi, ram_mb, display, battery, one sensor and one camera per line
//!   codec h264|hevc        what the picture will be (the Dell chose among the codecs above and its encoders)
//!   size WxH               the picture's size (the next picture decodes that)
//!   fit contain|cover|stretch
//!   camera ID on WxH FPS   a camera's H.264 on channel 2 (needs the camera permission: asked on the first try) / camera ID off
//!   torch CAMERA on|off    the flash of a camera (ids from `info`)
//!   keys on|off            the buttons (volume, back...): `k NAME down|up`
//!   battery on|off         `b LEVEL STATUS TEMP PLUGGED` now and when it changes
//!   sensor NAME on HZ      `s NAME TIMESTAMP_NS V...` until `sensor NAME off` or the end of the session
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
pub fn handle_line(sh: &Shared, line: &str) -> (String, bool) {
    let t: Vec<&str> = line.split_whitespace().collect();
    let (ww, wh) = (sh.win_w.load(Ordering::Relaxed), sh.win_h.load(Ordering::Relaxed));
    let mut out = String::new();
    match t.as_slice() {
        [] => return (String::new(), false),
        ["hello"] => out.push_str(&format!(
            "hello {} {} {}x{} 0 {} codecs={} caps={}\n",
            sh.id,
            state::model(),
            ww,
            wh,
            if ww >= wh { "landscape" } else { "portrait" },
            sh.codecs.get_or_init(crate::decoder::probe),
            sh.caps.get_or_init(|| if crate::info::has_flash() { "screen,info,sensors,keys,battery,camera,torch".into() } else { "screen,info,sensors,keys,battery,camera".into() })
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
        ["touch", v @ ("on" | "off")] => {
            sh.touch_on.store(*v == "on", Ordering::Relaxed);
            out.push_str("ok\n");
        }
        ["keys", v @ ("on" | "off")] => {
            sh.keys_on.store(*v == "on", Ordering::Relaxed);
            out.push_str("ok\n");
        }
        ["battery", v @ ("on" | "off")] => {
            sh.battery_on.store(*v == "on", Ordering::Relaxed);
            if *v == "on" {
                crate::aoa::battery_event(true);
            }
            out.push_str("ok\n");
        }
        ["camera", cam, "on", size, fps] => {
            let wh = size.split_once('x').and_then(|(w, h)| Some((w.parse::<i32>().ok()?, h.parse::<i32>().ok()?)));
            match (wh, fps.parse::<i32>()) {
                (Some((w, h)), Ok(fps)) if w >= 160 && h >= 120 && w <= 3840 && h <= 2160 && (1..=60).contains(&fps) => {
                    if !crate::aoa::camera_permission(true) {
                        out.push_str("error camera permission: allow it on the device, then ask again\n");
                    } else {
                        match crate::camera::start(cam, w, h, fps) {
                            Ok(()) => out.push_str("ok\n"),
                            Err(e) => out.push_str(&format!("error {e}\n")),
                        }
                    }
                }
                _ => out.push_str("error camera ID on WxH FPS\n"),
            }
        }
        ["camera", _, "off"] => {
            crate::camera::stop();
            out.push_str("ok\n");
        }
        ["torch", cam, v @ ("on" | "off")] => match crate::aoa::torch(cam, *v == "on") {
            Ok(()) => out.push_str("ok\n"),
            Err(e) => out.push_str(&format!("error {e}\n")),
        },
        ["sensor", name, "on", hz] => match hz.parse::<f32>() {
            Ok(hz) if hz > 0.0 && hz <= 1000.0 && crate::sensors::on(name, hz) => out.push_str("ok\n"),
            Ok(_) => out.push_str("error no such sensor, or a rate from 0.1 to 1000 Hz\n"),
            Err(_) => out.push_str("error sensor NAME on HZ\n"),
        },
        ["sensor", name, "off"] => {
            crate::sensors::off(name);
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
        *sh.out.lock().unwrap() = c.try_clone().ok().map(|s| Box::new(s) as Box<dyn Write + Send>);
        for line in BufReader::new(c).lines().map_while(Result::ok) {
            let (out, quit) = handle_line(sh, &line);
            if quit || w.write_all(out.as_bytes()).is_err() {
                break;
            }
        }
        *sh.out.lock().unwrap() = None;
        session_over(sh);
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

/// One line the device says on its own, to the Dell (if there is a session).
pub fn send_event(sh: &Shared, line: &str) {
    let mut g = sh.out.lock().unwrap();
    if let Some(s) = g.as_mut() {
        if s.write_all(format!("{line}\n").as_bytes()).is_err() {
            *g = None;
        }
    }
}

/// A touch to the Dell, if it asked for them.
pub fn send_touch(sh: &Shared, action: &str, id: i32, x: f32, y: f32) {
    if sh.touch_on.load(Ordering::Relaxed) {
        send_event(sh, &format!("t {} {} {:.4} {:.4}", action, id, x, y));
    }
}

/// The session ended: nothing the Dell asked for goes on without it.
pub fn session_over(sh: &Shared) {
    sh.touch_on.store(false, Ordering::Relaxed);
    sh.keys_on.store(false, Ordering::Relaxed);
    sh.battery_on.store(false, Ordering::Relaxed);
    crate::sensors::off_all();
    crate::camera::stop();
}
