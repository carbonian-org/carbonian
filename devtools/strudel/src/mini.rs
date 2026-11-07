//! Mini notation: the little language inside the quotes, `"bd [sd cp]*2 <hh oh> ~ bd(3,8)"`.
//!
//!   a b c      one step each, in one cycle          a*2   twice as fast            a/2   half as fast
//!   [a b]      a group: it takes one step           a!3   three copies             a@3   three steps long
//!   <a b>      one per cycle, in turn               a _   (or `_`) held a step longer
//!   a, b       together                             a(3,8)  3 hits spread over 8 steps, `a(3,8,2)` turned
//!   ~ or -     a rest                               a*<2 3>  the factor is a pattern too
//!
//! Every word remembers where it was in the text (`base` is where the string starts in the program), so an
//! editor can light the one that is playing.

use crate::frac::Frac;
use crate::pattern::Pattern;
use crate::value::Value;

struct Step {
    pat: Pattern,
    weight: Frac,
}

struct P<'a> {
    s: &'a [u8],
    i: usize,
    base: usize,
    /// Each `?` and `|` takes the next number, so two of them do not drop or pick the same way.
    seed: u32,
}

enum Factor {
    Const(Frac),
    Pat(Pattern),
}

/// The pattern a mini notation string means.
///
/// # Errors
/// What is wrong and where (a byte position in the string).
pub fn parse(src: &str, base: usize) -> Result<Pattern, String> {
    let mut p = P { s: src.as_bytes(), i: 0, base, seed: 0 };
    let pat = p.stack(None)?;
    p.skip_ws();
    if p.i < p.s.len() {
        return Err(format!("mini notation: unexpected {:?} at {}", p.s[p.i] as char, p.i));
    }
    Ok(pat)
}

const STOPPERS: &[u8] = b"[]<>(),*/!@?{}|";

impl P<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }

    fn standalone(&self, at: usize) -> bool {
        let after = self.s.get(at + 1).copied();
        after.is_none_or(|c| c.is_ascii_whitespace() || c == b']' || c == b'>' || c == b',')
    }

    fn expect(&mut self, c: u8) -> Result<(), String> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("mini notation: expected {:?} at {}", c as char, self.i))
        }
    }

    /// Parts separated by commas, all at once.
    fn stack(&mut self, close: Option<u8>) -> Result<Pattern, String> {
        let mut parts = vec![self.sequence(close)?];
        let sep = self.peek().filter(|c| *c == b',' || *c == b'|');
        while sep.is_some() && self.peek() == sep {
            self.i += 1;
            parts.push(self.sequence(close)?);
        }
        if parts.len() == 1 {
            return Ok(parts.remove(0));
        }
        if sep == Some(b'|') {
            // one of them, picked at random each cycle
            let rand = crate::random::rand().early(Frac::from_f64(0.0001 * f64::from(self.seed))).segment(Frac::ONE);
            self.seed += 3;
            return Ok(crate::random::choose_in_with(&rand, parts));
        }
        Ok(Pattern::stack(parts))
    }

    fn sequence(&mut self, close: Option<u8>) -> Result<Pattern, String> {
        let steps = self.steps(close)?;
        Ok(cat_steps(steps))
    }

    fn steps(&mut self, close: Option<u8>) -> Result<Vec<Step>, String> {
        let mut steps: Vec<Step> = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                None => break,
                Some(c) if Some(c) == close || c == b',' || c == b'|' => break,
                Some(b'_') if self.standalone(self.i) => {
                    self.i += 1;
                    match steps.last_mut() {
                        Some(last) => last.weight = last.weight + Frac::ONE,
                        None => return Err("mini notation: `_` with nothing before it".into()),
                    }
                    continue;
                }
                Some(b'!') if self.standalone(self.i) => {
                    self.i += 1;
                    let Some(last) = steps.last() else { return Err("mini notation: `!` with nothing before it".into()) };
                    let again = Step { pat: last.pat.clone(), weight: last.weight };
                    steps.push(again);
                    continue;
                }
                _ => {}
            }
            let mut pat = self.term()?;
            let mut weight = Frac::ONE;
            let mut copies = 1usize;
            loop {
                match self.peek() {
                    Some(b'*') => {
                        self.i += 1;
                        pat = fast_by(&pat, self.factor()?, false);
                    }
                    Some(b'/') => {
                        self.i += 1;
                        pat = fast_by(&pat, self.factor()?, true);
                    }
                    Some(b'!') if !self.standalone(self.i) => {
                        self.i += 1;
                        copies += self.number_after_bang();
                    }
                    Some(b'@') => {
                        self.i += 1;
                        weight = Frac::from_f64(self.number()?);
                    }
                    Some(b'(') => {
                        self.i += 1;
                        let (k, n, r) = self.euclid_args()?;
                        pat = pat.euclid(k, n, r);
                    }
                    Some(b'?') => {
                        self.i += 1;
                        let amount = if self.peek().is_some_and(|c| c.is_ascii_digit() || c == b'.') { self.number()? } else { 0.5 };
                        let rand = crate::random::rand().early(Frac::from_f64(0.0001 * f64::from(self.seed)));
                        // the reference parser takes three numbers for each `?` (its grammar tries a rule three
                        // times), so the seeds of the question marks are 0, 3, 6...
                        self.seed += 3;
                        pat = crate::random::degrade_by_with(&pat, &rand, amount);
                    }
                    _ => break,
                }
            }
            // `a!` (a bang attached to a word and nothing after) is one more copy
            for _ in 0..copies {
                steps.push(Step { pat: pat.clone(), weight });
            }
        }
        Ok(steps)
    }

    fn number_after_bang(&mut self) -> usize {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        std::str::from_utf8(&self.s[start..self.i]).ok().and_then(|t| t.parse::<usize>().ok()).map_or(1, |n| n.saturating_sub(1))
    }

    fn number(&mut self) -> Result<f64, String> {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit() || c == b'.' || c == b'-') {
            self.i += 1;
        }
        std::str::from_utf8(&self.s[start..self.i])
            .ok()
            .and_then(|t| t.parse::<f64>().ok())
            .ok_or_else(|| format!("mini notation: a number was expected at {start}"))
    }

    fn factor(&mut self) -> Result<Factor, String> {
        match self.peek() {
            Some(b'<' | b'[') => Ok(Factor::Pat(self.term()?)),
            _ => Ok(Factor::Const(Frac::from_f64(self.number()?))),
        }
    }

    fn euclid_args(&mut self) -> Result<(i64, i64, i64), String> {
        let mut args = Vec::new();
        loop {
            self.skip_ws();
            args.push(self.number()? as i64);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b')') => {
                    self.i += 1;
                    break;
                }
                _ => return Err(format!("mini notation: `(` needs `)` at {}", self.i)),
            }
        }
        match args.as_slice() {
            [k, n] => Ok((*k, *n, 0)),
            [k, n, r] => Ok((*k, *n, *r)),
            _ => Err("mini notation: euclid takes (pulses, steps) or (pulses, steps, rotation)".into()),
        }
    }

    fn term(&mut self) -> Result<Pattern, String> {
        match self.peek() {
            Some(b'[') => {
                self.i += 1;
                let p = self.stack(Some(b']'))?;
                self.expect(b']')?;
                Ok(p)
            }
            Some(b'<') => {
                self.i += 1;
                let p = self.alternation()?;
                self.expect(b'>')?;
                Ok(p)
            }
            Some(b'~') => {
                self.i += 1;
                Ok(Pattern::silence())
            }
            Some(b'-') if self.standalone(self.i) => {
                self.i += 1;
                Ok(Pattern::silence())
            }
            Some(c) if !c.is_ascii_whitespace() && !STOPPERS.contains(&c) => Ok(self.atom()),
            other => Err(format!("mini notation: unexpected {:?} at {}", other.map(|c| c as char), self.i)),
        }
    }

    /// `<a b, c d e>`: each comma part goes through its steps one per cycle; the parts play together.
    fn alternation(&mut self) -> Result<Pattern, String> {
        let mut parts = Vec::new();
        loop {
            let steps = self.steps(Some(b'>'))?;
            let mut pats = Vec::new();
            for s in steps {
                let times = s.weight.to_f64().round().max(1.0) as usize;
                pats.extend((0..times).map(|_| s.pat.clone()));
            }
            parts.push(Pattern::slowcat(pats));
            if self.peek() == Some(b',') {
                self.i += 1;
            } else {
                break;
            }
        }
        Ok(if parts.len() == 1 { parts.remove(0).with_steps(Some(Frac::ONE)) } else { Pattern::stack(parts) })
    }

    fn atom(&mut self) -> Pattern {
        let start = self.i;
        while self.peek().is_some_and(|c| !c.is_ascii_whitespace() && !STOPPERS.contains(&c)) {
            self.i += 1;
        }
        let word = String::from_utf8_lossy(&self.s[start..self.i]).into_owned();
        let v = word.parse::<f64>().map_or_else(|_| Value::Str(word.into()), Value::Num);
        Pattern::pure(v, vec![(self.base + start, self.base + self.i)])
    }
}

fn cat_steps(steps: Vec<Step>) -> Pattern {
    if steps.is_empty() {
        return Pattern::silence();
    }
    // the step count of a sequence is how many steps it has (their weights, when there are any)
    let total = steps.iter().fold(Frac::ZERO, |a, s| a + s.weight);
    let counted = if steps.iter().all(|s| s.weight == Frac::ONE) { Frac::int(i64::try_from(steps.len()).unwrap_or(0)) } else { total };
    let result = if steps.len() == 1 {
        // one step is the step itself (a cat of one would cut it at every cycle)
        steps.into_iter().next().map_or_else(Pattern::silence, |s| s.pat)
    } else if steps.iter().all(|s| s.weight == Frac::ONE) {
        Pattern::fastcat(steps.into_iter().map(|s| s.pat).collect())
    } else {
        Pattern::timecat(steps.into_iter().map(|s| (s.weight, s.pat)).collect())
    };
    result.with_steps(Some(counted))
}

fn fast_by(pat: &Pattern, factor: Factor, slow: bool) -> Pattern {
    match factor {
        Factor::Const(f) => {
            if slow { pat.slow(f) } else { pat.fast(f) }
        }
        Factor::Pat(fp) => {
            let pat = pat.clone();
            Pattern::bind_inner(&fp, move |v| {
                let f = Frac::from_f64(v.as_f64().unwrap_or(1.0));
                if slow { pat.slow(f) } else { pat.fast(f) }
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(src: &str, cycles: i64) -> Vec<String> {
        let p = parse(src, 0).unwrap();
        let mut v: Vec<String> = p
            .query_arc(Frac::ZERO, Frac::int(cycles))
            .iter()
            .filter(|h| h.has_onset())
            .map(|h| format!("{}-{} {}", h.whole_or_part().begin.show(), h.whole_or_part().end.show(), h.value.json()))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn a_sequence() {
        assert_eq!(show("a b", 1), ["0-1/2 \"a\"", "1/2-1 \"b\""]);
    }

    #[test]
    fn groups_alternation_rests() {
        assert_eq!(show("a [b c]", 1), ["0-1/2 \"a\"", "1/2-3/4 \"b\"", "3/4-1 \"c\""]);
        assert_eq!(show("<a b>", 2), ["0-1 \"a\"", "1-2 \"b\""]);
        assert_eq!(show("a ~", 1), ["0-1/2 \"a\""]);
    }

    #[test]
    fn modifiers() {
        assert_eq!(show("a*2", 1), ["0-1/2 \"a\"", "1/2-1 \"a\""]);
        assert_eq!(show("a@3 b", 1), ["0-3/4 \"a\"", "3/4-1 \"b\""]);
        assert_eq!(show("a!2 b", 1), ["0-1/3 \"a\"", "1/3-2/3 \"a\"", "2/3-1 \"b\""]);
        assert_eq!(show("a _ b", 1), ["0-2/3 \"a\"", "2/3-1 \"b\""]);
        assert_eq!(show("a(3,8)", 1).len(), 3);
    }

    #[test]
    fn stacks_and_numbers() {
        assert_eq!(show("a, b", 1).len(), 2);
        assert_eq!(show("0 1.5 -2", 1), ["0-1/3 0", "1/3-2/3 1.5", "2/3-1 -2"]);
    }

    #[test]
    fn locations_point_into_the_text() {
        let p = parse("ab cd", 10).unwrap();
        let haps = p.query_arc(Frac::ZERO, Frac::ONE);
        let mut locs: Vec<(usize, usize)> = haps.iter().flat_map(|h| h.locs.clone()).collect();
        locs.sort_unstable();
        assert_eq!(locs, [(10, 12), (13, 15)]);
    }
}
