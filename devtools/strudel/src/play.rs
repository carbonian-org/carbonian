//! From patterns to notes: a thread asks the pattern what happens in the next moments and hands each event to
//! the MIDI port with the time it is due.

use crate::frac::Frac;
use crate::lang::note_number;
use crate::midi::Out;
use crate::pattern::{Hap, Pattern};
use crate::value::Value;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How far ahead the notes are handed to the sequencer.
const AHEAD: Duration = Duration::from_millis(120);
const TICK: Duration = Duration::from_millis(20);

/// General MIDI percussion: a sound name to its key (on channel 10).
const DRUMS: &[(&str, u8)] = &[
    ("bd", 36), ("kick", 36), ("808bd", 36), ("rim", 37), ("sd", 38), ("sn", 38), ("snare", 38), ("808sd", 38), ("cp", 39), ("clap", 39), ("lt", 41),
    ("hh", 42), ("ch", 42), ("hat", 42), ("808hc", 42), ("mt", 45), ("tom", 45), ("oh", 46), ("808oh", 46), ("ht", 48), ("cr", 49), ("crash", 49),
    ("rd", 51), ("ride", 51), ("cb", 56), ("cowbell", 56), ("tb", 54), ("perc", 60),
];

/// What the player is told to do, and what it can say back.
#[derive(Debug)]
pub struct Shared {
    pub pattern: Pattern,
    pub cps: f64,
    pub playing: bool,
    /// Source locations of the events that sounded last (for the editor to light).
    pub lit: Vec<(Instant, Vec<(usize, usize)>)>,
    pub error: Option<String>,
    pub quit: bool,
    /// The instruments the running program names; the player routes them when this changes.
    pub instruments: Vec<crate::rig::Instrument>,
    pub generation: u64,
    /// Ask the player to silence everything now (the screen's stop, and leaving).
    pub panic: bool,
    /// Where the play head is, in cycles (for the piano roll).
    pub cycle: f64,
}

impl Shared {
    #[must_use]
    pub fn new() -> Shared {
        Shared { pattern: Pattern::silence(), cps: 0.5, playing: false, lit: Vec::new(), error: None, quit: false, instruments: Vec::new(), generation: 0, panic: false, cycle: 0.0 }
    }
}

impl Default for Shared {
    fn default() -> Shared {
        Shared::new()
    }
}

/// The MIDI of one event: (channel 0-15, note, velocity 1-127), or None when it makes no note.
#[must_use]
pub fn note_of(v: &Value) -> Option<(u8, u8, u8)> {
    let (sound, note, n, gain, chan) = match v {
        Value::Map(_) => (v.get("s"), v.get("note"), v.get("n"), v.get("gain").or_else(|| v.get("velocity")).or_else(|| v.get("vel")), v.get("midichan").or_else(|| v.get("chan"))),
        // a bare number or note name (`"e5 g5"`, `seq("c3")`) is a note, as it is where Strudel's own player gets it
        Value::Num(_) | Value::Str(_) => (None, Some(v), None, None, None),
        Value::Bool(_) | Value::List(_) => return None,
    };
    let as_num = |x: &Value| match x {
        Value::Num(n) => Some(*n),
        Value::Str(s) => s.parse().ok().or_else(|| note_number(s)),
        _ => None,
    };
    let drum = match sound {
        Some(Value::Str(s)) => DRUMS.iter().find(|(name, _)| *name == &**s).map(|(_, k)| *k),
        _ => None,
    };
    let velocity = gain.and_then(as_num).map_or(100.0, |g| (g * 100.0).clamp(1.0, 127.0)) as u8;
    // `n` is a note number when there is no sound named; with a sound (`s("bass:3")`) it picks a sample, which is no pitch
    let pitch = note.and_then(as_num).or_else(|| if sound.is_none() { n.and_then(as_num) } else { None });
    let key = drum.map(f64::from).or(pitch)?;
    let channel = match chan.and_then(as_num) {
        Some(c) => (c as u8).saturating_sub(1).min(15),
        None if drum.is_some() => 9,
        None => 0,
    };
    Some((channel, key.round().clamp(0.0, 127.0) as u8, velocity))
}

/// Plays until `Shared::quit`: the loop that turns cycles into wall-clock time.
pub fn run(shared: &Arc<Mutex<Shared>>, out: &Out) {
    let start = Instant::now();
    // the cycle count was `c0` when the clock read `t0`; it moves at `cps` cycles a second from there
    let (mut c0, mut t0, mut cps) = (0.0_f64, start, shared.lock().map_or(0.5, |s| s.cps));
    let mut queried = Frac::ZERO;
    let mut was_playing = false;
    let mut routed_generation = 0;
    loop {
        std::thread::sleep(TICK);
        let (pattern, new_cps, playing, quit) = match shared.lock() {
            Ok(s) => (s.pattern.clone(), s.cps, s.playing, s.quit),
            Err(_) => return,
        };
        if quit {
            let _ = out.panic();
            return;
        }
        routes(shared, out, &mut routed_generation);
        if shared.lock().is_ok_and(|mut s| std::mem::take(&mut s.panic)) {
            let _ = out.panic();
        }
        let now = Instant::now();
        crate::ops::set_cps(new_cps);
        if (new_cps - cps).abs() > f64::EPSILON {
            c0 += now.duration_since(t0).as_secs_f64() * cps;
            t0 = now;
            cps = new_cps;
        }
        if !playing {
            was_playing = false;
            continue;
        }
        if !was_playing {
            // (re)start from here: the next cycle boundary would wait too long, so begin at the current position
            c0 += now.duration_since(t0).as_secs_f64() * cps;
            t0 = now;
            queried = Frac::from_f64(c0);
            was_playing = true;
        }
        if let Ok(mut s) = shared.lock() {
            s.cycle = c0 + now.duration_since(t0).as_secs_f64() * cps;
        }
        let horizon = c0 + (now + AHEAD).duration_since(t0).as_secs_f64() * cps;
        let end = Frac::from_f64(horizon);
        if end <= queried {
            continue;
        }
        let haps = pattern.query_arc(queried, end);
        queried = end;
        let mut lit = Vec::new();
        for h in haps.iter().filter(|h| h.has_onset()) {
            if let Err(e) = send(out, h, c0, t0, cps) {
                if let Ok(mut s) = shared.lock() {
                    s.error = Some(e);
                }
                continue;
            }
            if let Some(w) = h.whole {
                let at = t0 + Duration::from_secs_f64(((w.begin.to_f64() - c0) / cps).max(0.0));
                lit.push((at, h.locs.clone()));
            }
        }
        let _ = out.flush();
        if let Ok(mut s) = shared.lock() {
            s.lit.retain(|(at, _)| *at + Duration::from_millis(400) > now);
            s.lit.extend(lit);
        }
    }
}

/// A controller change in a value: (channel 0-15, controller, 0-127). `ccv` is 0..1, the way Strudel has it.
#[must_use]
pub fn cc_of(v: &Value) -> Option<(u8, u8, u8)> {
    let ccn = v.get("ccn").and_then(Value::as_f64)?;
    let ccv = v.get("ccv").and_then(Value::as_f64)?;
    let channel = v.get("midichan").or_else(|| v.get("chan")).and_then(Value::as_f64).map_or(0, |c| (c as u8).saturating_sub(1).min(15));
    Some((channel, ccn.round().clamp(0.0, 127.0) as u8, (ccv * 127.0).round().clamp(0.0, 127.0) as u8))
}

fn send(out: &Out, h: &Hap, c0: f64, t0: Instant, cps: f64) -> Result<(), String> {
    let Some(w) = h.whole else { return Ok(()) };
    if let Some((channel, controller, value)) = cc_of(&h.value) {
        let secs = (w.begin.to_f64() - c0) / cps;
        let to = match h.value.get("to") {
            Some(Value::Str(s)) => Some(s.to_string()),
            _ => None,
        };
        return out.cc(t0 + Duration::from_secs_f64(secs.max(0.0)), channel, controller, value, to.as_deref());
    }
    let Some((channel, key, velocity)) = note_of(&h.value) else { return Ok(()) };
    let secs = (w.begin.to_f64() - c0) / cps;
    let at = t0 + Duration::from_secs_f64(secs.max(0.0));
    let legato = h.value.get("legato").or_else(|| h.value.get("clip")).and_then(Value::as_f64).unwrap_or(0.9);
    let len = Duration::from_secs_f64(((w.end - w.begin).to_f64() / cps * legato).max(0.005));
    let to = match h.value.get("to") {
        Some(Value::Str(s)) => Some(s.to_string()),
        _ => None,
    };
    // a plugin of this program takes the event's controls as parameters, just before the note
    if let Some(engine) = to.as_deref().and_then(crate::clap::engine)
        && let Value::Map(m) = &h.value
    {
        for (control, v) in m.iter() {
            for action in crate::maps::control_params(&engine.kind, control, v, Some(i16::from(key))) {
                match action {
                    crate::maps::Action::Param(name, value) => {
                        if std::env::var_os("STRUDEL_TRACE").is_some() {
                            eprintln!("param {name} = {value:.4} ({})", engine.param(&name).map_or("no such parameter", |_| "sent"));
                        }
                        if let Some(p) = engine.param(&name) {
                            engine.send(at, crate::clap::Ev::Param { id: p.id, value: p.min + value * (p.max - p.min) });
                        }
                    }
                    crate::maps::Action::Real(name, value) => {
                        if let Some(p) = engine.param(&name) {
                            engine.send(at, crate::clap::Ev::Param { id: p.id, value: value.clamp(p.min, p.max) });
                        }
                    }
                    crate::maps::Action::Word(name, word) => {
                        // a plugin that lists its choices by name is told the value; ours read the word itself (SysEx)
                        if std::env::var_os("STRUDEL_TRACE").is_some() {
                            eprintln!("word {name} = {word} -> {:?}", engine.choice(&name, &word));
                        }
                        if name == "PROGRAM"
                            && let Some(i) = engine.program_index(&word)
                            && let Some(p) = engine.param(&name)
                        {
                            engine.send(at, crate::clap::Ev::Param { id: p.id, value: i as f64 });
                        } else if let Some(p) = engine.param(&name).filter(|p| !p.choices.is_empty()) {
                            if let Some(v) = engine.choice(&name, &word) {
                                engine.send(at, crate::clap::Ev::Param { id: p.id, value: v });
                            }
                        } else if let Some(ev) = crate::clap::Ev::word(&name, &word) {
                            engine.send(at, ev);
                        }
                    }
                }
            }
        }
    }
    out.note(at, len, channel, key, velocity, to.as_deref())
}

/// Opens the ports of the instruments a program asked for (once per run of the program).
fn routes(shared: &Arc<Mutex<Shared>>, out: &Out, done: &mut u64) {
    let (list, generation) = match shared.lock() {
        Ok(s) => (s.instruments.clone(), s.generation),
        Err(_) => return,
    };
    if generation == *done {
        return;
    }
    *done = generation;
    for inst in list {
        if let Some(client) = inst.client()
            && let Err(e) = out.route(&inst.name, client)
            && let Ok(mut s) = shared.lock()
        {
            s.error = Some(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(src: &str) -> Value {
        let p = crate::lang::run(src).unwrap();
        p.pattern.query_arc(Frac::ZERO, Frac::ONE).remove(0).value
    }

    #[test]
    fn a_bare_note_name_is_a_note() {
        assert_eq!(note_of(&Value::Str("e5".into())), Some((0, 76, 100)));
        assert_eq!(note_of(&Value::Num(60.0)), Some((0, 60, 100)));
        assert_eq!(note_of(&Value::Str("bd".into())), None);
    }

    #[test]
    fn drums_go_to_channel_ten() {
        assert_eq!(note_of(&v("s(\"bd\")")), Some((9, 36, 100)));
        assert_eq!(note_of(&v("s(\"hh\").gain(0.5)")), Some((9, 42, 50)));
    }

    #[test]
    fn notes_names_and_numbers() {
        assert_eq!(note_of(&v("note(\"c3\")")), Some((0, 48, 100)));
        assert_eq!(note_of(&v("n(\"60\").midichan(3)")), Some((2, 60, 100)));
        assert_eq!(note_of(&v("s(\"nothing\")")), None);
    }
}
