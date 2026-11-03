// The microphone: pw-cat records 16 kHz mono s16 from PipeWire (the default source, or the one named), a frame
// every 30 ms; its level goes to the box, and a voice detector (the level over the room's own noise) cuts what is
// said into utterances, sent to the core. It only listens for an utterance while armed (push to talk) or in auto,
// and never while muted or while the core thinks or speaks (it would hear itself).
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const RATE: usize = 16000;
const FRAME: usize = RATE * 30 / 1000;
const START_FRAMES: usize = 3; // 90 ms over the threshold: speech begins
const END_FRAMES: usize = 27; // 0.8 s under it: speech ended
const PRE_ROLL: usize = 10; // 0.3 s kept from before the start
const MAX_FRAMES: usize = 15 * 1000 / 30;
const ARMED_FOR: Duration = Duration::from_secs(8);

#[derive(Debug, Default)]
pub struct Shared {
    level: AtomicU32,          // dBFS × -10, 0 = full scale
    pub speech: AtomicBool,     // a voice now
    pub armed: AtomicBool,      // push to talk: take the next utterance
    pub auto: AtomicBool,       // take every utterance
    pub muted: AtomicBool,
    pub busy: AtomicBool,       // thinking or speaking: do not listen
    pub alive: AtomicBool,      // the recorder runs
}

impl Shared {
    pub fn level_db(&self) -> f32 {
        -(self.level.load(Ordering::Relaxed) as f32) / 10.0
    }
    fn set_level(&self, db: f32) {
        self.level.store((-db * 10.0).clamp(0.0, 1000.0) as u32, Ordering::Relaxed);
    }
    pub fn listening(&self) -> bool {
        (self.armed.load(Ordering::Relaxed) || self.auto.load(Ordering::Relaxed)) && !self.muted.load(Ordering::Relaxed) && !self.busy.load(Ordering::Relaxed)
    }
}

#[derive(Debug)]
pub enum Heard {
    Utterance(Vec<i16>),
    Nothing,          // armed, and nothing was said in time
    Failed(String),   // the recorder could not run
}

fn dbfs(frame: &[i16]) -> f32 {
    let sum: f64 = frame.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    let rms = (sum / frame.len() as f64).sqrt() / 32768.0;
    if rms <= 1e-5 { -100.0 } else { (20.0 * rms.log10()) as f32 }
}

#[derive(Debug, Default)]
struct Detector {
    floor: f32,
    above: usize,
    below: usize,
    on: bool,
    pre: std::collections::VecDeque<Vec<i16>>,
    taken: Vec<i16>,
    frames: usize,
}

impl Detector {
    fn new() -> Detector {
        Detector { floor: -60.0, ..Detector::default() }
    }

    // a frame in; an utterance out when one ended
    fn feed(&mut self, frame: &[i16], db: f32, listening: bool) -> Option<Vec<i16>> {
        // over the room's noise; low floors, for a microphone with little gain (the Scarlett here peaks at -37 dB)
        let start = (self.floor + 10.0).max(-58.0);
        let stay = (self.floor + 5.0).max(-63.0);
        if !self.on {
            self.floor = (self.floor * 0.98 + db * 0.02).clamp(-90.0, -30.0);   // the room's noise, slowly
            self.pre.push_back(frame.to_vec());
            if self.pre.len() > PRE_ROLL {
                self.pre.pop_front();
            }
            self.above = if db > start { self.above + 1 } else { 0 };
            if self.above >= START_FRAMES && listening {
                self.on = true;
                self.taken = self.pre.drain(..).flatten().collect();
                self.frames = 0;
                self.below = 0;
            }
            return None;
        }
        self.taken.extend_from_slice(frame);
        self.frames += 1;
        self.below = if db < stay { self.below + 1 } else { 0 };
        if self.below >= END_FRAMES || self.frames >= MAX_FRAMES || !listening {
            self.on = false;
            self.above = 0;
            let u = std::mem::take(&mut self.taken);
            // too short to be a word: a knock, a click
            return (listening && u.len() > RATE * 4 / 10).then_some(u);
        }
        None
    }
}

pub fn listen(target: Option<String>, shared: Arc<Shared>, out: Sender<Heard>) {
    std::thread::spawn(move || {
        let mut cmd = Command::new("pw-cat");
        cmd.args(["--record", "--raw", "--rate", "16000", "--channels", "1", "--format", "s16", "--latency", "30ms"]);
        if let Some(t) = &target {
            cmd.args(["--target", t]);
        }
        cmd.arg("-").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = out.send(Heard::Failed(format!("pw-cat: {e}")));
                return;
            }
        };
        shared.alive.store(true, Ordering::Relaxed);
        let mut pipe = child.stdout.take().expect("piped");
        let mut buf = vec![0u8; FRAME * 2];
        let mut det = Detector::new();
        let mut armed_at: Option<Instant> = None;
        while pipe.read_exact(&mut buf).is_ok() {
            let frame: Vec<i16> = buf.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
            let db = dbfs(&frame);
            shared.set_level(db);
            let listening = shared.listening();
            let armed = shared.armed.load(Ordering::Relaxed);
            if armed && armed_at.is_none() {
                armed_at = Some(Instant::now());
            } else if !armed {
                armed_at = None;
            }
            let utter = det.feed(&frame, db, listening);
            shared.speech.store(det.on, Ordering::Relaxed);
            if let Some(u) = utter {
                shared.armed.store(false, Ordering::Relaxed);
                if out.send(Heard::Utterance(u)).is_err() {
                    break;
                }
            } else if !det.on && armed_at.is_some_and(|t| t.elapsed() > ARMED_FOR) {
                shared.armed.store(false, Ordering::Relaxed);
                let _ = out.send(Heard::Nothing);
            }
        }
        shared.alive.store(false, Ordering::Relaxed);
        let _ = child.kill();
        let _ = child.wait();
        let _ = out.send(Heard::Failed("the microphone's recorder stopped".into()));
    });
}

// 16 kHz mono s16 samples as a WAV file
pub fn wav(samples: &[i16]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&(RATE as u32).to_le_bytes());
    b.extend_from_slice(&(RATE as u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(amp: f64) -> Vec<i16> {
        (0..FRAME).map(|i| (amp * 32767.0 * (i as f64 * 0.3).sin()) as i16).collect()
    }

    #[test]
    fn cuts_an_utterance() {
        let mut d = Detector::new();
        let quiet = tone(0.0005);
        let loud = tone(0.3);
        for _ in 0..100 {
            assert!(d.feed(&quiet, dbfs(&quiet), true).is_none());
        }
        for _ in 0..40 {
            assert!(d.feed(&loud, dbfs(&loud), true).is_none());
        }
        assert!(d.on);
        let mut got = None;
        for _ in 0..40 {
            got = got.or(d.feed(&quiet, dbfs(&quiet), true));
        }
        let u = got.expect("an utterance");
        assert!(u.len() >= 40 * FRAME);
    }

    #[test]
    fn deaf_when_not_listening() {
        let mut d = Detector::new();
        let loud = tone(0.3);
        for _ in 0..60 {
            assert!(d.feed(&loud, dbfs(&loud), false).is_none());
        }
        assert!(!d.on);
    }

    #[test]
    fn wav_header() {
        let w = wav(&[0, 1, -1]);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(w.len(), 44 + 6);
    }
}
