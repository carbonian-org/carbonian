//! One device: its identity, the frames that go to it, the answers and the lines it says on its own. Nothing here knows about USB: the frames go through `Out`,
//! and the reader of the transport calls `on_frame`, so the tests use a device that is a few lines of code.
use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Where the frames go.
pub trait Out: Send + Sync {
    fn write(&self, data: &[u8]) -> io::Result<()>;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub id: String,
    pub model: String,
    pub size: (i32, i32),
    pub caps: Vec<String>,
    pub codecs: Vec<String>,
    pub key: String, // where it is plugged: usb:BUS-PORT.PORT
}

impl Info {
    /// `hello ID MODEL WxH DPI ORIENTATION [codecs=a,b] [caps=a,b]`
    pub fn from_hello(line: &str, key: &str) -> Option<Info> {
        let t: Vec<&str> = line.split_whitespace().collect();
        if t.len() < 6 || t[0] != "hello" {
            return None;
        }
        let (w, h) = t[3].split_once('x')?;
        let list = |p: &str| t[6..].iter().find_map(|x| x.strip_prefix(p)).map(|v| v.split(',').filter(|s| !s.is_empty()).map(String::from).collect()).unwrap_or_default();
        let mut caps: Vec<String> = list("caps=");
        if caps.is_empty() {
            caps = vec!["screen".into()]; // an app that does not say is the screen app of the first version
        }
        let mut codecs: Vec<String> = list("codecs=");
        if codecs.is_empty() {
            codecs = vec!["h264".into()];
        }
        Some(Info { id: t[1].into(), model: t[2].into(), size: (w.parse().ok()?, h.parse().ok()?), caps, codecs, key: key.into() })
    }

    /// The line `list` and `watch` give: `device ID MODEL WxH caps=... codecs=... key=...`
    pub fn line(&self) -> String {
        format!("device {} {} {}x{} caps={} codecs={} key={}", self.id, self.model, self.size.0, self.size.1, self.caps.join(","), self.codecs.join(","), self.key)
    }
}

struct FrameSub {
    ch: u8,
    tx: Sender<Vec<u8>>,
}

struct Sub {
    prefixes: Vec<String>,
    tx: Sender<String>,
}

pub struct Dev {
    pub info: Mutex<Info>,
    out: Box<dyn Out>,
    ctl_lock: Mutex<()>,
    pending: Mutex<Option<Sender<String>>>,
    subs: Mutex<Vec<Sub>>,
    frame_subs: Mutex<Vec<FrameSub>>,
    lines: Mutex<Vec<u8>>,
    leases: Mutex<BTreeMap<String, Vec<(u64, f32)>>>,
    next_lease: std::sync::atomic::AtomicU64,
    pub gone: AtomicBool,
}

/// The first words of the lines a device says without being asked.
const UNSOLICITED: [&str; 4] = ["t", "k", "s", "b"];

impl Dev {
    pub fn new(info: Info, out: Box<dyn Out>) -> Arc<Dev> {
        Arc::new(Dev { info: Mutex::new(info), out, ctl_lock: Mutex::new(()), pending: Mutex::new(None), subs: Mutex::new(Vec::new()), frame_subs: Mutex::new(Vec::new()), lines: Mutex::new(Vec::new()), leases: Mutex::new(BTreeMap::new()), next_lease: std::sync::atomic::AtomicU64::new(1), gone: AtomicBool::new(false) })
    }

    pub fn id(&self) -> String {
        self.info.lock().unwrap().id.clone()
    }

    /// One frame: `[channel][length u32 BE][payload]`, in one write.
    pub fn frame(&self, ch: u8, payload: &[u8]) -> io::Result<()> {
        if self.gone.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let mut m = Vec::with_capacity(5 + payload.len());
        m.push(ch);
        m.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        m.extend_from_slice(payload);
        let r = self.out.write(&m);
        if r.is_err() {
            self.gone.store(true, Ordering::Relaxed);
        }
        r
    }

    /// A frame from the device (the transport's reader calls this).
    pub fn on_frame(&self, ch: u8, payload: &[u8]) {
        if ch != 0 {
            // the picture of a camera (channel 2): whole frames to whoever asked for the channel; one that left is forgotten
            self.frame_subs.lock().unwrap().retain(|s| s.ch != ch || s.tx.send(payload.to_vec()).is_ok());
            return;
        }
        let mut buf = self.lines.lock().unwrap();
        buf.extend_from_slice(payload);
        while let Some(nl) = buf.iter().position(|&b| b == b'\n') {
            let line = String::from_utf8_lossy(&buf[..nl]).trim_end_matches('\r').to_string();
            buf.drain(..=nl);
            drop(buf);
            self.on_line(&line);
            buf = self.lines.lock().unwrap();
        }
        if buf.len() > 1 << 20 {
            buf.clear(); // a line that never ends
        }
    }

    fn on_line(&self, line: &str) {
        let first = line.split_whitespace().next().unwrap_or("");
        if UNSOLICITED.contains(&first) {
            self.subs.lock().unwrap().retain(|s| {
                if !s.prefixes.is_empty() && !s.prefixes.iter().any(|p| p == first) {
                    return true;
                }
                s.tx.send(line.to_string()).is_ok()
            });
        } else if let Some(tx) = self.pending.lock().unwrap().as_ref() {
            let _ = tx.send(line.to_string());
        }
    }

    /// Asks the device a line of the control protocol and returns the lines of its answer (without the closing `end`). One request at a time.
    pub fn request(&self, line: &str, wait: Duration) -> Result<Vec<String>, String> {
        let _turn = self.ctl_lock.lock().unwrap();
        let (tx, rx) = channel();
        *self.pending.lock().unwrap() = Some(tx);
        let sent = self.frame(0, format!("{line}\n").as_bytes());
        let mut out = Vec::new();
        let result = match sent {
            Err(e) => Err(format!("the device is not there ({e})")),
            Ok(()) => loop {
                match rx.recv_timeout(wait) {
                    Ok(l) if l == "end" => break Ok(()),
                    Ok(l) => out.push(l),
                    Err(_) => break Err("the device did not answer".to_string()),
                }
            },
        };
        *self.pending.lock().unwrap() = None;
        result.map(|()| out)
    }

    /// The lines the device says on its own whose first word is one of `prefixes` (all of them when none).
    pub fn subscribe(&self, prefixes: Vec<String>) -> Receiver<String> {
        let (tx, rx) = channel();
        self.subs.lock().unwrap().push(Sub { prefixes, tx });
        rx
    }

    /// Like `subscribe`, into a channel the caller already has (to hear of something else on it too).
    pub fn subscribe_to(&self, prefixes: Vec<String>, tx: Sender<String>) {
        self.subs.lock().unwrap().push(Sub { prefixes, tx });
    }

    /// The frames of a channel (2: a camera's H.264 units), whole, as the device sent them.
    pub fn subscribe_frames(&self, ch: u8, tx: Sender<Vec<u8>>) {
        self.frame_subs.lock().unwrap().push(FrameSub { ch, tx });
    }

    /// What it takes to switch a thing on the device, and off: `kind` is `sensor NAME`, `keys` or `battery`. Several clients may want one thing: it is switched
    /// on for the first (at the highest rate asked), the rate follows who is left, it is switched off when the last lets go.
    fn lease_lines(kind: &str, hz: f32) -> (String, String) {
        match kind.split_once(' ') {
            Some(("sensor", name)) => (format!("sensor {name} on {hz}"), format!("sensor {name} off")),
            Some(("camera", id)) => (format!("camera {id} on 1280x720 {}", hz.round().max(1.0) as u32), format!("camera {id} off")),
            _ => (format!("{kind} on"), format!("{kind} off")),
        }
    }

    /// Takes the thing on the device for a client. Err: what the device said when it refused (no such sensor...), and nothing is held.
    pub fn lease(&self, kind: &str, hz: f32) -> Result<u64, String> {
        let mut all = self.leases.lock().unwrap();
        let id = self.next_lease.fetch_add(1, Ordering::Relaxed);
        let held = all.entry(kind.to_string()).or_default();
        let before = held.iter().map(|l| l.1).fold(0.0f32, f32::max);
        held.push((id, hz));
        let now = held.iter().map(|l| l.1).fold(0.0f32, f32::max);
        if held.len() == 1 || now > before {
            let (on, _) = Dev::lease_lines(kind, now);
            let r = self.request(&on, Duration::from_secs(3));
            let refused = match &r {
                Ok(lines) => lines.iter().find(|l| l.starts_with("error")).cloned(),
                Err(e) => Some(format!("error {e}")),
            };
            if let Some(e) = refused {
                let held = all.get_mut(kind).unwrap();
                held.retain(|l| l.0 != id);
                if held.is_empty() {
                    all.remove(kind);
                }
                return Err(e);
            }
        }
        Ok(id)
    }

    /// A client lets go: the rate comes down to who is left, or the thing is switched off.
    pub fn release(&self, kind: &str, id: u64) {
        let mut all = self.leases.lock().unwrap();
        let Some(held) = all.get_mut(kind) else { return };
        let before = held.iter().map(|l| l.1).fold(0.0f32, f32::max);
        held.retain(|l| l.0 != id);
        if held.is_empty() {
            all.remove(kind);
            let (_, off) = Dev::lease_lines(kind, 0.0);
            let _ = self.request(&off, Duration::from_secs(3));
        } else {
            let now = held.iter().map(|l| l.1).fold(0.0f32, f32::max);
            if now < before {
                let (on, _) = Dev::lease_lines(kind, now);
                let _ = self.request(&on, Duration::from_secs(3));
            }
        }
    }

    pub fn mark_gone(&self) {
        self.gone.store(true, Ordering::Relaxed);
        self.subs.lock().unwrap().clear(); // the receivers see the end
        self.frame_subs.lock().unwrap().clear();
    }
}

/// The frames of a byte stream: `push` bytes as they come, `next` gives the whole frames.
#[derive(Default)]
pub struct FrameBuf {
    buf: VecDeque<u8>,
}

impl FrameBuf {
    pub fn push(&mut self, data: &[u8]) {
        self.buf.extend(data);
    }
    /// Err: the stream is lost (a frame that is too long).
    pub fn next(&mut self) -> Result<Option<(u8, Vec<u8>)>, ()> {
        if self.buf.len() < 5 {
            return Ok(None);
        }
        let len = u32::from_be_bytes([self.buf[1], self.buf[2], self.buf[3], self.buf[4]]) as usize;
        if len > 8 << 20 {
            return Err(());
        }
        if self.buf.len() < 5 + len {
            return Ok(None);
        }
        let ch = self.buf[0];
        self.buf.drain(..5);
        Ok(Some((ch, self.buf.drain(..len).collect())))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A device that answers from a script: for every line asked, the lines it says back.
    pub struct Fake {
        pub dev: Mutex<Option<std::sync::Weak<Dev>>>,
        pub script: Vec<(&'static str, Vec<&'static str>)>,
        pub sent: Mutex<Vec<(u8, Vec<u8>)>>,
    }

    impl Out for Arc<Fake> {
        fn write(&self, data: &[u8]) -> io::Result<()> {
            let mut fb = FrameBuf::default();
            fb.push(data);
            while let Ok(Some((ch, p))) = fb.next() {
                self.sent.lock().unwrap().push((ch, p.clone()));
                if ch == 0 {
                    let line = String::from_utf8_lossy(&p).trim().to_string();
                    if let Some((_, answer)) = self.script.iter().find(|(q, _)| *q == line) {
                        let dev = self.dev.lock().unwrap().as_ref().and_then(|w| w.upgrade());
                        if let Some(d) = dev {
                            let text: String = answer.iter().map(|l| format!("{l}\n")).collect::<String>() + "end\n";
                            std::thread::spawn(move || d.on_frame(0, text.as_bytes()));
                        }
                    }
                }
            }
            Ok(())
        }
    }

    pub fn fake_dev(id: &str, script: Vec<(&'static str, Vec<&'static str>)>) -> (Arc<Dev>, Arc<Fake>) {
        let fake = Arc::new(Fake { dev: Mutex::new(None), script, sent: Mutex::new(Vec::new()) });
        let info = Info { id: id.into(), model: "FakePad".into(), size: (800, 600), caps: vec!["screen".into()], codecs: vec!["h264".into()], key: "usb:9-9".into() };
        let dev = Dev::new(info, Box::new(fake.clone()));
        *fake.dev.lock().unwrap() = Some(Arc::downgrade(&dev));
        (dev, fake)
    }

    #[test]
    fn hello_is_read_with_and_without_the_new_words() {
        let i = Info::from_hello("hello baee741f9aaabb0f SM-P615 2000x1200 0 landscape codecs=h264,hevc caps=screen,sensors", "usb:1-3").unwrap();
        assert_eq!((i.id.as_str(), i.size, i.caps.len(), i.codecs.len()), ("baee741f9aaabb0f", (2000, 1200), 2, 2));
        let old = Info::from_hello("hello abc M 800x600 0 portrait", "usb:1-1").unwrap();
        assert_eq!((old.caps, old.codecs), (vec!["screen".to_string()], vec!["h264".to_string()]));
        assert!(Info::from_hello("bye", "x").is_none());
        assert!(i.line().starts_with("device baee741f9aaabb0f SM-P615 2000x1200 caps=screen,sensors codecs=h264,hevc"));
    }

    #[test]
    fn frames_come_whole_whatever_the_chunks() {
        let mut fb = FrameBuf::default();
        let mut wire = vec![0u8, 0, 0, 0, 3];
        wire.extend_from_slice(b"abc");
        wire.extend_from_slice(&[1, 0, 0, 0, 1, 9]);
        for chunk in wire.chunks(2) {
            fb.push(chunk);
        }
        assert_eq!(fb.next(), Ok(Some((0, b"abc".to_vec()))));
        assert_eq!(fb.next(), Ok(Some((1, vec![9]))));
        assert_eq!(fb.next(), Ok(None));
        fb.push(&[0, 255, 255, 255, 255]);
        assert_eq!(fb.next(), Err(()));
    }

    #[test]
    fn leases_switch_on_for_the_first_and_off_for_the_last() {
        let (dev, fake) = fake_dev(
            "d1",
            vec![("sensor accel on 10", vec!["ok"]), ("sensor accel on 50", vec!["ok"]), ("sensor accel off", vec!["ok"]), ("sensor nope on 10", vec!["error no such sensor"])],
        );
        let lines = |f: &Arc<Fake>| -> Vec<String> { f.sent.lock().unwrap().iter().filter(|(c, _)| *c == 0).map(|(_, p)| String::from_utf8_lossy(p).trim().to_string()).collect() };
        let a = dev.lease("sensor accel", 10.0).unwrap();
        let b = dev.lease("sensor accel", 10.0).unwrap(); // the same rate: nothing to say to the device
        assert_eq!(lines(&fake), vec!["sensor accel on 10".to_string()]);
        let c = dev.lease("sensor accel", 50.0).unwrap(); // a higher one: the rate goes up
        dev.release("sensor accel", c); // and comes down
        dev.release("sensor accel", a);
        assert!(!lines(&fake).contains(&"sensor accel off".to_string()), "b still holds it");
        dev.release("sensor accel", b);
        assert_eq!(lines(&fake), vec!["sensor accel on 10", "sensor accel on 50", "sensor accel on 10", "sensor accel off"]);
        assert!(dev.lease("sensor nope", 10.0).unwrap_err().starts_with("error no such sensor"));
    }

    #[test]
    fn a_request_gets_its_answer_and_events_go_to_subscribers() {
        let (dev, _) = fake_dev("d1", vec![("get", vec!["fit contain", "size 800x600"])]);
        let rx = dev.subscribe(vec!["t".into()]);
        let all = dev.subscribe(vec![]);
        dev.on_frame(0, b"t down 0 0.5 0.5\nk vol+ down\n");
        assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), "t down 0 0.5 0.5");
        assert!(rx.try_recv().is_err(), "a key is not a touch");
        assert_eq!(all.recv().unwrap(), "t down 0 0.5 0.5");
        assert_eq!(all.recv().unwrap(), "k vol+ down");
        assert_eq!(dev.request("get", Duration::from_secs(2)).unwrap(), vec!["fit contain".to_string(), "size 800x600".to_string()]);
        assert!(dev.request("nothing", Duration::from_millis(200)).is_err());
    }
}
