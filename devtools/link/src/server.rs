//! The socket of the daemon: one line protocol, and a connection is one thing (docs/link.md):
//!   list | watch | ctl ID LINE | video ID | events ID [FIRSTWORD ...] | stream ID sensor NAME HZ | stream ID keys | stream ID battery | stream ID torch CAMERA
use crate::reg::Registry;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::time::Duration;

pub fn serve(reg: Arc<Registry>, listener: UnixListener) {
    for c in listener.incoming().flatten() {
        let reg = reg.clone();
        std::thread::Builder::new().name("link-client".into()).spawn(move || handle(reg, c)).ok();
    }
}

fn say(s: &mut UnixStream, text: &str) -> bool {
    s.write_all(text.as_bytes()).is_ok()
}

fn handle(reg: Arc<Registry>, stream: UnixStream) {
    let Ok(mut out) = stream.try_clone() else { return };
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let line = line.trim_end().to_string();
    let (verb, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
    match verb {
        "list" => {
            let mut text = String::new();
            for i in reg.list() {
                text.push_str(&i.line());
                text.push('\n');
            }
            text.push_str("end\n");
            say(&mut out, &text);
        }
        "watch" => {
            let rx = reg.watch();
            while let Ok(l) = rx.recv() {
                if !say(&mut out, &format!("{l}\n")) {
                    break;
                }
            }
        }
        "ctl" => {
            let (id, req) = rest.split_once(' ').unwrap_or((rest, ""));
            let Some(dev) = reg.get(id) else {
                say(&mut out, "error no such device\n");
                return;
            };
            if req.is_empty() {
                say(&mut out, "error ctl ID LINE\n");
                return;
            }
            match dev.request(req, Duration::from_secs(3)) {
                Ok(lines) => {
                    let mut text = lines.join("\n");
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str("end\n");
                    say(&mut out, &text);
                }
                Err(e) => {
                    say(&mut out, &format!("error {e}\n"));
                }
            }
        }
        "video" => {
            let Some(dev) = reg.get(rest.trim()) else {
                say(&mut out, "error no such device\n");
                return;
            };
            if !say(&mut out, "ok\n") {
                return;
            }
            // the client writes picture messages: 4 bytes of length (big endian), the message; each goes out whole on channel 1, its length included
            let inner = reader.get_mut();
            loop {
                let mut len = [0u8; 4];
                if inner.read_exact(&mut len).is_err() {
                    break;
                }
                let n = u32::from_be_bytes(len) as usize;
                if n > 8 << 20 {
                    break;
                }
                let mut msg = vec![0u8; 4 + n];
                msg[..4].copy_from_slice(&len);
                if inner.read_exact(&mut msg[4..]).is_err() || dev.frame(1, &msg).is_err() {
                    break;
                }
            }
        }
        "events" => {
            let mut words = rest.split_whitespace();
            let Some(id) = words.next() else {
                say(&mut out, "error events ID [FIRSTWORD ...]\n");
                return;
            };
            let Some(dev) = reg.get(id) else {
                say(&mut out, "error no such device\n");
                return;
            };
            let rx = dev.subscribe(words.map(String::from).collect());
            if !say(&mut out, "ok\n") {
                return;
            }
            while let Ok(l) = rx.recv() {
                if !say(&mut out, &format!("{l}\n")) {
                    break;
                }
            }
        }
        "stream" if rest.split_whitespace().nth(1) == Some("camera") => {
            // stream ID camera CAMERA [FPS]: a camera of the device on for as long as the connection lives; each H.264 unit it sends comes back as [4 bytes of length][flags][8 bytes of
            // time in us][the unit] (flags: 1 key frame, 2 codec config: the parameter sets, to be put before the first key frame)
            let w: Vec<&str> = rest.split_whitespace().collect();
            let (id, cam, fps) = (w[0], w.get(2).copied().unwrap_or("0"), w.get(3).and_then(|f| f.parse::<f32>().ok()).unwrap_or(15.0));
            let Some(dev) = reg.get(id) else {
                say(&mut out, "error no such device\n");
                return;
            };
            if !(1.0..=60.0).contains(&fps) {
                say(&mut out, "error a rate from 1 to 60 frames a second\n");
                return;
            }
            let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
            dev.subscribe_frames(2, tx.clone());
            let kind = format!("camera {cam}");
            let lease = match dev.lease(&kind, fps) {
                Ok(l) => l,
                Err(e) => {
                    say(&mut out, &format!("{e}\n"));
                    return;
                }
            };
            if !say(&mut out, "ok\n") {
                dev.release(&kind, lease);
                return;
            }
            let mut eof = reader.into_inner();
            std::thread::spawn(move || {
                let mut b = [0u8; 64];
                while eof.read(&mut b).unwrap_or(0) > 0 {}
                let _ = tx.send(Vec::new()); // an empty frame is the end
            });
            while let Ok(f) = rx.recv() {
                if f.is_empty() {
                    break;
                }
                let mut m = (f.len() as u32).to_be_bytes().to_vec();
                m.extend_from_slice(&f);
                if out.write_all(&m).is_err() {
                    break;
                }
            }
            dev.release(&kind, lease);
        }
        "stream" => {
            // a thing switched on on the device for as long as this connection lives (reference counted: dev.lease), its lines coming back
            let w: Vec<&str> = rest.split_whitespace().collect();
            let (kind, first, filter_name) = match w.as_slice() {
                [id, "sensor", name, hz] => (format!("sensor {name}"), (*id, hz.parse::<f32>().unwrap_or(0.0)), Some(name.to_string())),
                [id, "keys"] => ("keys".to_string(), (*id, 1.0), None),
                [id, "battery"] => ("battery".to_string(), (*id, 1.0), None),
                [id, "torch", cam] => (format!("torch {cam}"), (*id, 1.0), None),
                _ => {
                    say(&mut out, "error stream ID sensor NAME HZ | stream ID keys | stream ID battery | stream ID torch CAMERA\n");
                    return;
                }
            };
            let Some(dev) = reg.get(first.0) else {
                say(&mut out, "error no such device\n");
                return;
            };
            if first.1 <= 0.0 || first.1 > 1000.0 {
                say(&mut out, "error a rate from 0.1 to 1000 Hz\n");
                return;
            }
            let prefix = match kind.split_whitespace().next() { Some("sensor") => "s", Some("keys") => "k", Some("torch") => "\u{0}none", _ => "b" }; // the torch says nothing: the connection only holds it
            let (tx, rx) = std::sync::mpsc::channel::<String>();
            dev.subscribe_to(vec![prefix.to_string()], tx.clone());
            let lease = match dev.lease(&kind, first.1) {
                Ok(l) => l,
                Err(e) => {
                    say(&mut out, &format!("{e}\n"));
                    return;
                }
            };
            if !say(&mut out, "ok\n") {
                dev.release(&kind, lease);
                return;
            }
            // the client leaving is heard on its own thread (a sensor that says nothing would never show it by a failed write)
            let mut eof = reader.into_inner();
            std::thread::spawn(move || {
                let mut b = [0u8; 64];
                while eof.read(&mut b).unwrap_or(0) > 0 {}
                let _ = tx.send("\u{0}eof".to_string());
            });
            while let Ok(l) = rx.recv() {
                if l == "\u{0}eof" {
                    break;
                }
                if filter_name.as_deref().is_some_and(|n| l.split_whitespace().nth(1) != Some(n)) {
                    continue;
                }
                if !say(&mut out, &format!("{l}\n")) {
                    break;
                }
            }
            dev.release(&kind, lease);
        }
        _ => {
            say(&mut out, "error list | watch | ctl ID LINE | video ID | events ID [FIRSTWORD ...] | stream ID sensor NAME HZ | keys | battery\n");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dev::tests::fake_dev;
    use std::io::BufRead;

    fn start(reg: &Arc<Registry>) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("link-test-{}-{:?}.sock", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
        let _ = std::fs::remove_file(&path);
        let l = UnixListener::bind(&path).unwrap();
        let r = reg.clone();
        std::thread::spawn(move || serve(r, l));
        path
    }

    fn ask(path: &std::path::Path, line: &str) -> Vec<String> {
        let mut s = UnixStream::connect(path).unwrap();
        s.write_all(format!("{line}\n").as_bytes()).unwrap();
        let mut v = Vec::new();
        for l in BufReader::new(s).lines().map_while(Result::ok) {
            if l == "end" {
                break;
            }
            v.push(l);
        }
        v
    }

    #[test]
    fn a_camera_stream_is_leased_and_its_frames_come_back_whole() {
        let reg = Registry::new();
        let path = start(&reg);
        let (dev, fake) = fake_dev("d2", vec![("camera 0 on 1280x720 15", vec!["ok"]), ("camera 0 off", vec!["ok"])]);
        reg.add(dev.clone());
        let mut c = UnixStream::connect(&path).unwrap();
        c.write_all(b"stream d2 camera 0 15\n").unwrap();
        let mut r = BufReader::new(c.try_clone().unwrap());
        let mut ok = String::new();
        r.read_line(&mut ok).unwrap();
        assert_eq!(ok.trim(), "ok");
        dev.on_frame(2, &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0x67]); // codec config
        dev.on_frame(2, &[1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0x65]); // a key frame
        let mut got = Vec::new();
        for _ in 0..2 {
            let mut len = [0u8; 4];
            std::io::Read::read_exact(&mut r, &mut len).unwrap();
            let mut f = vec![0u8; u32::from_be_bytes(len) as usize];
            std::io::Read::read_exact(&mut r, &mut f).unwrap();
            got.push(f);
        }
        assert_eq!((got[0][0], got[1][0]), (2, 1));
        drop(r);
        drop(c); // the client leaves: the camera goes off on the device
        for _ in 0..100 {
            if fake.sent.lock().unwrap().iter().any(|(ch, p)| *ch == 0 && String::from_utf8_lossy(p).trim() == "camera 0 off") {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let lines: Vec<String> = fake.sent.lock().unwrap().iter().filter(|(c, _)| *c == 0).map(|(_, p)| String::from_utf8_lossy(p).trim().to_string()).collect();
        assert_eq!(lines, vec!["camera 0 on 1280x720 15".to_string(), "camera 0 off".to_string()]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn list_ctl_events_video_and_watch() {
        let reg = Registry::new();
        let path = start(&reg);
        assert!(ask(&path, "list").is_empty());
        let watcher = UnixStream::connect(&path).unwrap();
        (&watcher).write_all(b"watch\n").unwrap();
        let mut wr = BufReader::new(watcher);

        let (dev, fake) = fake_dev("d1", vec![("info", vec!["model FakePad", "battery 75 2 289"])]);
        reg.add(dev.clone());
        let mut l = String::new();
        wr.read_line(&mut l).unwrap();
        assert!(l.starts_with("up device d1 FakePad 800x600"), "{l}");

        assert_eq!(ask(&path, "list").len(), 1);
        assert_eq!(ask(&path, "ctl d1 info"), vec!["model FakePad".to_string(), "battery 75 2 289".to_string()]);
        assert_eq!(ask(&path, "ctl nobody info"), vec!["error no such device".to_string()]);

        // events: only the touches
        let mut ev = UnixStream::connect(&path).unwrap();
        ev.write_all(b"events d1 t\n").unwrap();
        let mut er = BufReader::new(ev.try_clone().unwrap());
        let mut ok = String::new();
        er.read_line(&mut ok).unwrap();
        assert_eq!(ok.trim(), "ok");
        dev.on_frame(0, b"k vol+ down\nt down 0 0.25 0.75\n");
        let mut t = String::new();
        er.read_line(&mut t).unwrap();
        assert_eq!(t.trim(), "t down 0 0.25 0.75");

        // video: a message goes out whole on channel 1
        let mut v = UnixStream::connect(&path).unwrap();
        v.write_all(b"video d1\n").unwrap();
        let mut vr = BufReader::new(v.try_clone().unwrap());
        let mut vok = String::new();
        vr.read_line(&mut vok).unwrap();
        assert_eq!(vok.trim(), "ok");
        v.write_all(&[0, 0, 0, 3, 7, 8, 9]).unwrap();
        for _ in 0..50 {
            if fake.sent.lock().unwrap().iter().any(|(ch, _)| *ch == 1) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let sent = fake.sent.lock().unwrap();
        let (_, p) = sent.iter().find(|(ch, _)| *ch == 1).expect("a picture frame");
        assert_eq!(p, &vec![0, 0, 0, 3, 7, 8, 9]);

        // the device leaves
        reg.remove(&dev);
        let mut d = String::new();
        wr.read_line(&mut d).unwrap();
        assert_eq!(d.trim(), "down d1");
        let _ = std::fs::remove_file(&path);
    }
}
