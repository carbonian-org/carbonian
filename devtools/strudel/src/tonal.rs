//! Scales and chords as numbers: the notes of a scale from its name (`C:minor`, `Eb:melodic:minor`), a note pulled
//! to the nearest note of a scale, a note moved by scale degrees, and a chord symbol (`Cm7`) as the notes of a
//! voicing. The scale and chord dictionaries (scales.rs, chords.rs) are tonal's.

use crate::voicings::DICTS;
use crate::scales::SCALES;

/// A scale: a tonic (pitch class and octave) and the semitones of its degrees above it.
#[derive(Clone, Debug, PartialEq)]
pub struct Scale {
    pub tonic_pc: i32,
    pub tonic_oct: i32,
    pub intervals: Vec<i32>,
}

/// A pitch class (0-11) from a note name's letter and accidentals, and what is left of the text after them.
fn pitch_class(s: &str) -> Option<(i32, &str)> {
    let mut chars = s.chars();
    let base = match chars.next()?.to_ascii_lowercase() {
        'c' => 0,
        'd' => 2,
        'e' => 4,
        'f' => 5,
        'g' => 7,
        'a' => 9,
        'b' => 11,
        _ => return None,
    };
    let mut acc = 0;
    let mut used = 1;
    for c in s[1..].chars() {
        match c {
            '#' | 's' => acc += 1,
            'b' | 'f' => acc -= 1,
            _ => break,
        }
        used += 1;
    }
    Some((base + acc, &s[used..]))
}

impl Scale {
    /// `C:minor`, `Eb4:dorian`, `C:melodic:minor` (the colons stand for the spaces of a scale's name).
    #[must_use]
    pub fn parse(spec: &str) -> Option<Scale> {
        let (tonic, rest) = spec.split_once(':')?;
        let (pc, oct_text) = pitch_class(tonic)?;
        let tonic_oct = if oct_text.is_empty() { 3 } else { oct_text.parse().ok()? };
        let name = rest.replace(':', " ").to_lowercase();
        let (_, intervals) = SCALES.iter().find(|(n, _)| *n == name)?;
        Some(Scale { tonic_pc: pc.rem_euclid(12), tonic_oct, intervals: intervals.iter().map(|&i| i32::from(i)).collect() })
    }

    fn len(&self) -> i32 {
        i32::try_from(self.intervals.len()).unwrap_or(1)
    }

    /// The MIDI note of a scale step (0 is the tonic, negative below, past the last wraps to the next octave).
    #[must_use]
    pub fn step(&self, step: f64) -> f64 {
        let step = step.ceil() as i32;
        let oct_offset = step.div_euclid(self.len());
        let idx = step.rem_euclid(self.len()) as usize;
        f64::from((self.tonic_oct + 1) * 12 + self.tonic_pc + self.intervals[idx] + 12 * oct_offset)
    }

    /// The note of the scale nearest to `midi`; a tie goes up.
    #[must_use]
    pub fn nearest(&self, midi: f64) -> f64 {
        let root = 12 + self.tonic_pc;
        let octave_diff = ((midi - f64::from(root)) / 12.0).floor() as i32;
        let mut aligned: Vec<i32> = self.intervals.iter().map(|i| root + i + 12 * octave_diff).collect();
        aligned.push(root + 12 + 12 * octave_diff);
        let mut best = aligned[0];
        for &m in &aligned {
            let (d, bd) = ((midi - f64::from(m)).abs(), (midi - f64::from(best)).abs());
            if d < bd || ((d - bd).abs() < f64::EPSILON && m > best) {
                best = m;
            }
        }
        f64::from(best)
    }

    /// `midi` moved `offset` degrees along the scale; None when the note is not in it.
    #[must_use]
    pub fn offset(&self, midi: f64, offset: i32) -> Option<f64> {
        let pc = (midi.round() as i32).rem_euclid(12);
        let idx = self.intervals.iter().position(|i| (self.tonic_pc + i).rem_euclid(12) == pc)?;
        let base = midi.round() as i32 - self.intervals[idx];
        let k = i32::try_from(idx).ok()? + offset;
        Some(f64::from(base + 12 * k.div_euclid(self.len()) + self.intervals[k.rem_euclid(self.len()) as usize]))
    }
}

/// An interval written as text (`5P`, `3m`), or a plain number of semitones.
#[must_use]
pub fn interval_text(text: &str) -> Option<f64> {
    text.parse().ok().or_else(|| interval_semitones(text).map(f64::from))
}

/// Semitones of an interval such as `3m`, `9M`, `5d`, `13A`, `8P`.
fn interval_semitones(text: &str) -> Option<i32> {
    let quality = text.chars().last()?;
    let degree: i32 = text[..text.len() - quality.len_utf8()].parse().ok()?;
    let simple = (degree - 1).rem_euclid(7);
    let base = [0, 2, 4, 5, 7, 9, 11][usize::try_from(simple).ok()?];
    let perfect = matches!(simple, 0 | 3 | 4);
    let adjust = match quality {
        'P' | 'M' => 0,
        'm' | 'd' if perfect => -1,
        'm' => -1,
        'd' => -2,
        'A' => 1,
        _ => return None,
    };
    Some(base + adjust + 12 * ((degree - 1).div_euclid(7)))
}

/// The notes (MIDI) a chord symbol (`Cm7`, `G7b13`) turns into with a voicing dictionary (`lefthand`, `triads`, `ireal`...),
/// aligned to an anchor note the way Strudel does (`below`, the default: the top note at or under the anchor; `above`:
/// the bottom note at or over it). None when the chord or the dictionary is not known.
#[must_use]
pub fn voicing(symbol: &str, dict: Option<&str>, anchor: Option<&str>, mode: Option<&str>) -> Option<Vec<f64>> {
    let table = DICTS.iter().find(|d| d.name == dict.unwrap_or("ireal"))?;
    // tokenize: a root (A-G and accidentals), the symbol up to a slash
    let root_len = 1 + symbol.chars().skip(1).take_while(|c| *c == 'b' || *c == '#').count();
    let (root, rest) = symbol.split_at(root_len);
    let kind = rest.split('/').next().unwrap_or("");
    let (pc, _) = pitch_class(root)?;
    let voicings: Vec<Vec<i32>> = table
        .voicings
        .iter()
        .find(|(s, _)| *s == kind)?
        .1
        .iter()
        .map(|v| v.split(' ').map(|i| i.parse().ok().or_else(|| interval_semitones(i))).collect::<Option<Vec<i32>>>())
        .collect::<Option<_>>()?;
    // as Strudel does it, the anchor and the mode come from the pattern's own `.anchor()` and `.mode()`, `c5` and
    // `below` by default: the dictionary's own are not used
    let above = mode == Some("above");
    let mult = if above { -1 } else { 1 };
    let anchor = crate::lang::note_number(anchor.unwrap_or("c5"))? as i32;
    let anchor_chroma = anchor.rem_euclid(12);
    let target = |v: &Vec<i32>| if above { v[0] } else { v[v.len() - 1] };
    let (mut best, mut min_distance) = (0usize, i32::MAX);
    let mut diffs = Vec::new();
    for (i, v) in voicings.iter().enumerate() {
        let diff = ((anchor_chroma - target(v) - pc) * mult).rem_euclid(12);
        if diff < min_distance {
            min_distance = diff;
            best = i;
        }
        diffs.push(diff * mult);
    }
    let voicing = &voicings[best];
    let anchor_midi = anchor - diffs[best];
    Some(voicing.iter().map(|v| f64::from(anchor_midi - target(voicing) + v)).collect())
}

/// The voicings of a chord symbol a dictionary has, each placed in a range (low, high MIDI) wherever its bottom note
/// can start: chord-voicings' `voicingsInRange`, as the older `.voicings()` uses it.
#[must_use]
pub fn voicings_in_range(symbol: &str, dict: &str, low: i32, high: i32) -> Vec<Vec<i32>> {
    let Some(table) = DICTS.iter().find(|d| d.name == dict) else { return Vec::new() };
    let root_len = 1 + symbol.chars().skip(1).take_while(|c| *c == 'b' || *c == '#').count();
    let (root, rest) = symbol.split_at(root_len.min(symbol.len()));
    let kind = rest.split('/').next().unwrap_or("");
    let Some((pc, _)) = pitch_class(root) else { return Vec::new() };
    let Some((_, entries)) = table.voicings.iter().find(|(s, _)| *s == kind) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in *entries {
        let Some(semis) = entry.split(' ').map(|i| i.parse().ok().or_else(|| interval_semitones(i))).collect::<Option<Vec<i32>>>() else { continue };
        let first = semis[0];
        let relative: Vec<i32> = semis.iter().map(|s| s - first).collect();
        let bottom = (pc + first).rem_euclid(12);
        for start in low..=high {
            if start.rem_euclid(12) == bottom && start + relative[relative.len() - 1] <= high {
                out.push(relative.iter().map(|r| start + r).collect());
            }
        }
    }
    out
}

/// The voicing whose top note is nearest the last one's (the first when there is no last).
#[must_use]
pub fn nearest_top(voicings: Vec<Vec<i32>>, last_top: Option<i32>) -> Option<Vec<i32>> {
    let Some(last) = last_top else { return voicings.into_iter().next() };
    let mut best: Option<Vec<i32>> = None;
    for v in voicings {
        let better = best.as_ref().is_none_or(|b| (last - v[v.len() - 1]).abs() < (last - b[b.len() - 1]).abs());
        if better {
            best = Some(v);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_of_c_minor() {
        let s = Scale::parse("C:minor").unwrap();
        assert_eq!(s.step(0.0), 48.0);
        assert_eq!(s.step(2.0), 51.0);
        assert_eq!(s.step(7.0), 60.0);
        assert_eq!(s.step(-1.0), 46.0);
    }

    #[test]
    fn nearest_and_offset() {
        let s = Scale::parse("C:minor").unwrap();
        // e4 (64) is between eb4 (63) and f4 (65): a tie goes up
        assert_eq!(s.nearest(64.0), 65.0);
        assert_eq!(s.nearest(63.0), 63.0);
        assert_eq!(s.offset(63.0, 2), Some(67.0));
        assert_eq!(s.offset(48.0, -1), Some(46.0));
        assert_eq!(s.offset(61.0, 1), None);
    }

    #[test]
    fn chords_are_voiced_under_the_anchor() {
        let v = voicing("Cm7", Some("lefthand"), None, None).unwrap();
        assert_eq!(v.len(), 4);
        // the default anchor is c5 (72): the top note is at or under it
        assert!(v.iter().all(|&n| n <= 72.0));
        assert_eq!(voicing("Xyz", Some("lefthand"), None, None), None);
        assert_eq!(interval_semitones("13M"), Some(21));
        assert_eq!(interval_semitones("5d"), Some(6));
        assert_eq!(interval_semitones("8P"), Some(12));
    }
}
