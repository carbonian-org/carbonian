//! What to look at while it plays: a piano roll of the next cycles (from the pattern itself, no sound needed) and a scope
//! of the sound that comes out (a recording of the system's output, taken only while the scope is on).

use crate::frac::Frac;
use crate::pattern::Pattern;
use crate::play::note_of;
use crate::value::Value;
use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write as _;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

const NAMES: [&str; 12] = ["c", "c#", "d", "d#", "e", "f", "f#", "g", "g#", "a", "a#", "b"];

#[must_use]
pub fn midi_name(key: i32) -> String {
    format!("{}{}", NAMES[key.rem_euclid(12) as usize], key.div_euclid(12) - 1)
}

/// One row of the roll: a pitch, or a drum.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Lane {
    drum: bool,
    key: i32,
    label: String,
}

/// The piano roll: `cycles` cycles from the start of the current one, `width` cells wide, at most `height` rows (the
/// notes first, highest on top, then the drums). The cell where the play head is, is drawn reversed. Every row is a
/// string with its colours; the first has the title.
#[must_use]
pub fn roll(pattern: &Pattern, cycle: f64, cycles: i64, width: usize, height: usize) -> Vec<String> {
    let start = cycle.floor();
    let begin = Frac::from_f64(start);
    let haps = pattern.query_arc(begin, begin + Frac::int(cycles));
    let mut lanes: BTreeMap<Lane, Vec<(f64, f64)>> = BTreeMap::new();
    for h in haps.iter().filter(|h| h.has_onset()) {
        let (Some(whole), Some((channel, key, _))) = (h.whole, note_of(&h.value)) else { continue };
        let drum = channel == 9;
        let label = if drum {
            match h.value.get("s") {
                Some(Value::Str(s)) => s.chars().take(4).collect(),
                _ => format!("d{key}"),
            }
        } else {
            midi_name(i32::from(key))
        };
        lanes.entry(Lane { drum, key: i32::from(key), label }).or_default().push((whole.begin.to_f64() - start, whole.end.to_f64() - start));
    }
    // the notes on top, the highest first; the drums under them
    let mut order: Vec<(&Lane, &Vec<(f64, f64)>)> = lanes.iter().collect();
    order.sort_by_key(|(l, _)| (l.drum, -l.key));
    let rows = height.saturating_sub(1);
    let at = ((cycle - start) / cycles as f64 * width as f64) as usize;
    let mut out = vec![format!("\x1b[1m pianoroll · {cycles} cycles from cycle {}\x1b[0m", start as i64)];
    for (lane, events) in order.into_iter().take(rows) {
        let mut cells = vec![' '; width];
        for &(b, e) in events {
            let c0 = ((b / cycles as f64) * width as f64) as usize;
            let c1 = (((e / cycles as f64) * width as f64).ceil() as usize).max(c0 + 1).min(width);
            for (i, c) in cells.iter_mut().enumerate().take(c1).skip(c0.min(width)) {
                *c = if i == c0 { '█' } else { '▒' };
            }
        }
        let colour = if lane.drum { "33" } else { "32" };
        let mut line = format!("\x1b[2m{:>4}\x1b[0m ", lane.label);
        for (i, c) in cells.iter().enumerate() {
            if i == at {
                let _ = write!(line, "\x1b[7m{}\x1b[0m", if *c == ' ' { '│' } else { *c });
            } else {
                let _ = write!(line, "\x1b[{colour}m{c}\x1b[0m");
            }
        }
        out.push(line);
    }
    out
}

/// The shape of a waveform in braille dots: `width` x `height` characters, each 2 x 4 dots. A quiet sound is a flat line
/// (the scale does not stretch below a floor).
#[must_use]
pub fn scope_lines(samples: &[i16], width: usize, height: usize) -> Vec<String> {
    let (dw, dh) = (width * 2, height * 4);
    let mut dots = vec![vec![false; dw]; dh];
    if !samples.is_empty() && dw > 0 && dh > 0 {
        let scale = f64::from(samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0).max(2000));
        let to_y = |v: f64| (((1.0 - v / scale) / 2.0) * (dh - 1) as f64).round().clamp(0.0, (dh - 1) as f64) as usize;
        for x in 0..dw {
            let from = x * samples.len() / dw;
            let to = ((x + 1) * samples.len() / dw).max(from + 1).min(samples.len());
            let (lo, hi) = samples[from..to].iter().fold((i16::MAX, i16::MIN), |(l, h), s| (l.min(*s), h.max(*s)));
            let (y0, y1) = (to_y(f64::from(hi)), to_y(f64::from(lo)));
            for row in dots.iter_mut().take(y1 + 1).skip(y0) {
                row[x] = true;
            }
        }
    }
    (0..height)
        .map(|r| {
            (0..width)
                .map(|c| {
                    let mut bits = 0;
                    for (dy, row_bits) in BITS.iter().enumerate() {
                        for (dx, bit) in row_bits.iter().enumerate() {
                            if dots[r * 4 + dy][c * 2 + dx] {
                                bits |= bit;
                            }
                        }
                    }
                    char::from_u32(0x2800 + bits).unwrap_or(' ')
                })
                .collect()
        })
        .collect()
}

/// A recording of what plays: `pw-record` on the output's monitor, mono at 24 kHz, kept as the last moments. It
/// runs only while this exists.
#[derive(Debug)]
pub struct Scope {
    child: Child,
    pub data: Arc<Mutex<VecDeque<i16>>>,
}

const KEEP: usize = 8000;

/// The braille dots of a cell, by row and column.
const BITS: [[u32; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];

impl Scope {
    /// Starts the recording; None without pw-record.
    #[must_use]
    pub fn start() -> Option<Scope> {
        let mut child = Command::new("pw-record")
            .args(["--raw", "--target", "@DEFAULT_AUDIO_SINK@", "-P", "stream.capture.sink=true", "--rate", "24000", "--channels", "1", "--format", "s16", "--latency", "20ms", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut out = child.stdout.take()?;
        let data = Arc::new(Mutex::new(VecDeque::with_capacity(KEEP)));
        let sink = data.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            let mut odd: Option<u8> = None;
            while let Ok(n) = out.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let Ok(mut d) = sink.lock() else { break };
                for &b in &buf[..n] {
                    match odd.take() {
                        None => odd = Some(b),
                        Some(lo) => {
                            if d.len() == KEEP {
                                d.pop_front();
                            }
                            d.push_back(i16::from_le_bytes([lo, b]));
                        }
                    }
                }
            }
        });
        Some(Scope { child, data })
    }

    #[must_use]
    pub fn samples(&self) -> Vec<i16> {
        self.data.lock().map(|d| d.iter().copied().collect()).unwrap_or_default()
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_names() {
        assert_eq!(midi_name(48), "c3");
        assert_eq!(midi_name(61), "c#4");
    }

    #[test]
    fn the_roll_has_a_row_for_each_pitch_and_the_notes_on_top() {
        let p = crate::lang::run("stack(note(\"c3 e3\"), s(\"bd*4\"))").unwrap().pattern;
        let rows = roll(&p, 0.0, 1, 16, 10);
        assert_eq!(rows.len(), 4, "title, e3, c3, bd");
        assert!(rows[1].contains("e3") && rows[2].contains("c3") && rows[3].contains("bd"));
        assert!(rows[3].matches('█').count() >= 4);
    }

    #[test]
    fn a_flat_scope_is_a_line_in_the_middle() {
        let lines = scope_lines(&[0; 64], 8, 2);
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|l| l.chars().count() == 8));
        // the middle of two rows is the border between them: dots in the bottom of the first and the top of the second
        assert!(lines[0].chars().any(|c| c != '\u{2800}') || lines[1].chars().any(|c| c != '\u{2800}'));
    }

    #[test]
    fn a_loud_scope_fills_the_height() {
        let wave: Vec<i16> = (0..256).map(|i| if i % 2 == 0 { 20000 } else { -20000 }).collect();
        let lines = scope_lines(&wave, 8, 2);
        assert!(lines[0].chars().all(|c| c != '\u{2800}') && lines[1].chars().all(|c| c != '\u{2800}'));
    }
}
