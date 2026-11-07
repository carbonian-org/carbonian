//! The heart of it, as in Tidal and Strudel: a pattern is a function from a span of time to the events (haps)
//! that happen in it. Everything else (speeding up, reversing, stacking...) builds a new function from old ones.

use crate::frac::Frac;
use crate::time::Span;
use crate::value::Value;
use std::sync::Arc;

/// An event: a value for the span `whole` (None for a continuous signal), of which `part` is the piece that this
/// query saw (a query that cuts an event in two sees two parts of one whole). `locs` are the positions in the
/// source text that made it, for the editor to light up.
#[derive(Clone, Debug, PartialEq)]
pub struct Hap {
    pub whole: Option<Span>,
    pub part: Span,
    pub value: Value,
    pub locs: Vec<(usize, usize)>,
    /// The scale a `.scale(...)` put the note in, for `scaleTranspose` after it (a context, not a value).
    pub scale: Option<Arc<str>>,
}

impl Hap {
    #[must_use]
    pub fn whole_or_part(&self) -> Span {
        self.whole.unwrap_or(self.part)
    }

    /// The event starts in this part (what a scheduler plays; the other parts are its continuation).
    #[must_use]
    pub fn has_onset(&self) -> bool {
        self.whole.is_some_and(|w| w.begin == self.part.begin)
    }

    fn with_time(&self, f: &impl Fn(Frac) -> Frac) -> Hap {
        Hap { whole: self.whole.map(|w| w.map(f)), part: self.part.map(f), value: self.value.clone(), locs: self.locs.clone(), scale: self.scale.clone() }
    }
}

type Query = dyn Fn(Span) -> Vec<Hap> + Send + Sync;

#[derive(Clone)]
pub struct Pattern {
    q: Arc<Query>,
    /// How many steps the pattern has in a cycle, when it has a count (Strudel's `_steps`, its "tactus"): the stepwise
    /// functions (`take`, `pace`, `stepcat`...) work on it. Most operations leave it out.
    steps: Option<Frac>,
}

impl std::fmt::Debug for Pattern {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pattern")
    }
}

impl Pattern {
    pub fn new(q: impl Fn(Span) -> Vec<Hap> + Send + Sync + 'static) -> Pattern {
        Pattern { q: Arc::new(q), steps: None }
    }

    /// The step count, if there is one.
    #[must_use]
    pub fn steps(&self) -> Option<Frac> {
        self.steps
    }

    #[must_use]
    pub fn with_steps(mut self, steps: Option<Frac>) -> Pattern {
        self.steps = steps;
        self
    }

    /// The least common multiple of the step counts there are (None when no pattern has one).
    #[must_use]
    pub fn lcm_steps<'a>(pats: impl IntoIterator<Item = &'a Pattern>) -> Option<Frac> {
        pats.into_iter().filter_map(Pattern::steps).reduce(Frac::lcm)
    }

    /// No events, no steps.
    #[must_use]
    pub fn nothing() -> Pattern {
        Pattern::silence().with_steps(Some(Frac::ZERO))
    }

    #[must_use]
    pub fn query(&self, span: Span) -> Vec<Hap> {
        (self.q)(span)
    }

    #[must_use]
    pub fn query_arc(&self, begin: Frac, end: Frac) -> Vec<Hap> {
        self.query(Span::new(begin, end))
    }

    #[must_use]
    pub fn silence() -> Pattern {
        Pattern::new(|_| Vec::new()).with_steps(Some(Frac::ONE))
    }

    /// A continuous value: a function of time, with no events of its own (`whole` is None). Asked over a span it
    /// answers with the value at the start of it (as Strudel's signals do); `segment` turns it into steps.
    #[must_use]
    pub fn signal(f: impl Fn(Frac) -> f64 + Send + Sync + 'static) -> Pattern {
        Pattern::new(move |span| {
            vec![Hap { whole: None, part: span, value: Value::Num(f(span.begin)), locs: Vec::new(), scale: None }]
        })
    }

    /// `n` steps a cycle, each with the value of `self` in the middle of it.
    #[must_use]
    pub fn segment(&self, n: Frac) -> Pattern {
        let steps = Pattern::pure(Value::Bool(true), Vec::new()).fast(n);
        steps.app_left(self, |_, v| v.clone()).with_steps(Some(n))
    }

    /// Numbers mapped from 0..1 to `lo..hi` (controls and words are left as they are).
    #[must_use]
    pub fn range(&self, lo: f64, hi: f64) -> Pattern {
        self.fmap(move |v| match v {
            Value::Num(x) => Value::Num(lo + x * (hi - lo)),
            other => other.clone(),
        })
    }

    /// One value, once a cycle.
    #[must_use]
    pub fn pure(v: Value, locs: Vec<(usize, usize)>) -> Pattern {
        Pattern::new(move |span| {
            span.cycles()
                .into_iter()
                .map(|s| {
                    let sam = s.begin.sam();
                    Hap { whole: Some(Span::new(sam, sam + Frac::ONE)), part: s, value: v.clone(), locs: locs.clone(), scale: None }
                })
                .collect()
        })
        .with_steps(Some(Frac::ONE))
    }

    /// The query cut at cycle boundaries, each piece asked on its own (most operations need that).
    #[must_use]
    pub fn split_queries(&self) -> Pattern {
        let p = self.clone();
        Pattern::new(move |span| span.cycles().into_iter().flat_map(|s| p.query(s)).collect())
    }

    #[must_use]
    pub fn fmap(&self, f: impl Fn(&Value) -> Value + Send + Sync + 'static) -> Pattern {
        let p = self.clone();
        Pattern::new(move |span| {
            p.query(span).into_iter().map(|h| Hap { value: f(&h.value), ..h }).collect()
        })
        .with_steps(self.steps)
    }

    /// Asks the pattern about other times (`qf`) and moves what it says back (`hf`).
    #[must_use]
    pub fn with_time(&self, qf: impl Fn(Frac) -> Frac + Send + Sync + 'static, hf: impl Fn(Frac) -> Frac + Send + Sync + 'static) -> Pattern {
        let p = self.clone();
        Pattern::new(move |span| p.query(span.map(&qf)).iter().map(|h| h.with_time(&hf)).collect()).with_steps(self.steps)
    }

    #[must_use]
    pub fn stack(pats: Vec<Pattern>) -> Pattern {
        let steps = Pattern::lcm_steps(&pats);
        Pattern::new(move |span| pats.iter().flat_map(|p| p.query(span)).collect()).with_steps(steps)
    }

    /// One pattern a cycle, in turn; each keeps its own time (the third cycle of `a` is its first cycle, not its third).
    #[must_use]
    pub fn slowcat(pats: Vec<Pattern>) -> Pattern {
        if pats.is_empty() {
            return Pattern::silence();
        }
        let n = pats.len() as i64;
        let steps = Pattern::lcm_steps(&pats);
        Pattern::new(move |span| {
            let cyc = span.begin.sam();
            let i = cyc.floor_i64().rem_euclid(n);
            let offset = cyc - Frac::new(cyc.floor_i64() - i, n);
            let p = &pats[usize::try_from(i).unwrap_or(0)];
            p.query(span.map(|t| t - offset)).iter().map(|h| h.with_time(&|t| t + offset)).collect()
        })
        .split_queries()
        .with_steps(steps)
    }

    /// Like `slowcat`, but each pattern runs on the clock of the whole (`every` needs that).
    #[must_use]
    pub fn slowcat_prime(pats: Vec<Pattern>) -> Pattern {
        if pats.is_empty() {
            return Pattern::silence();
        }
        let n = pats.len() as i64;
        Pattern::new(move |span| {
            let i = span.begin.sam().floor_i64().rem_euclid(n);
            pats[usize::try_from(i).unwrap_or(0)].query(span)
        })
        .split_queries()
    }

    /// All in one cycle, one after the other.
    #[must_use]
    pub fn fastcat(pats: Vec<Pattern>) -> Pattern {
        let n = pats.len();
        let single = pats.len() == 1;
        let result = Pattern::slowcat(pats).fast(Frac::int(i64::try_from(n).unwrap_or(1)));
        // as Strudel's fastcat: a sequence of several has that many steps
        if single { result } else { result.with_steps(Some(Frac::int(i64::try_from(n).unwrap_or(0)))) }
    }

    /// Steps of different weights in one cycle.
    #[must_use]
    pub fn timecat(steps: Vec<(Frac, Pattern)>) -> Pattern {
        let total = steps.iter().fold(Frac::ZERO, |a, (w, _)| a + *w);
        if total.is_zero() {
            return Pattern::silence();
        }
        let mut at = Frac::ZERO;
        let mut pats = Vec::new();
        for (w, p) in steps {
            pats.push(p.compress(at / total, (at + w) / total));
            at = at + w;
        }
        Pattern::stack(pats).with_steps(Some(total))
    }

    #[must_use]
    pub fn fast(&self, factor: Frac) -> Pattern {
        if factor.is_zero() {
            return Pattern::silence();
        }
        if factor < Frac::ZERO {
            return self.fast(-factor).rev();
        }
        self.with_time(move |t| t * factor, move |t| t / factor)
    }

    #[must_use]
    pub fn slow(&self, factor: Frac) -> Pattern {
        if factor.is_zero() {
            return Pattern::silence();
        }
        self.fast(Frac::ONE / factor)
    }

    #[must_use]
    pub fn early(&self, t: Frac) -> Pattern {
        self.with_time(move |x| x + t, move |x| x - t)
    }

    #[must_use]
    pub fn late(&self, t: Frac) -> Pattern {
        self.early(-t)
    }

    /// Each cycle backwards.
    #[must_use]
    pub fn rev(&self) -> Pattern {
        let p = self.clone();
        Pattern::new(move |span| {
            let cycle = span.begin.sam();
            let next = span.begin.next_sam();
            let reflect = |s: Span| Span::new(cycle + (next - s.end), cycle + (next - s.begin));
            p.query(reflect(span))
                .into_iter()
                .map(|h| Hap { whole: h.whole.map(reflect), part: reflect(h.part), value: h.value, locs: h.locs, scale: h.scale })
                .collect()
        })
        .split_queries()
        .with_steps(self.steps)
    }

    /// Squeezes each cycle into [begin, end] of the cycle, and nothing outside.
    #[must_use]
    pub fn compress(&self, begin: Frac, end: Frac) -> Pattern {
        if begin > end || begin > Frac::ONE || end > Frac::ONE || begin < Frac::ZERO || end < Frac::ZERO || begin == end {
            return Pattern::silence();
        }
        self.fast_gap(Frac::ONE / (end - begin)).late(begin)
    }

    /// Plays each cycle `factor` times faster in the cycle's start and leaves the rest empty.
    #[must_use]
    pub fn fast_gap(&self, factor: Frac) -> Pattern {
        if factor < Frac::ONE {
            return Pattern::silence();
        }
        let p = self.clone();
        Pattern::new(move |span| {
            let cycle = span.begin.sam();
            let bpos = ((span.begin - cycle) * factor).min(Frac::ONE);
            let epos = ((span.end - cycle) * factor).min(Frac::ONE);
            if bpos >= Frac::ONE {
                return Vec::new();
            }
            p.query(Span::new(cycle + bpos, cycle + epos))
                .into_iter()
                .filter_map(|h| {
                    let (b, e) = (h.part.begin, h.part.end);
                    let hc = b.sam();
                    let nb = (b - hc) / factor;
                    let ne = ((e - hc) / factor).min(Frac::ONE);
                    let part = Span::new(hc + nb, hc + ne);
                    let whole = h.whole.map(|w| Span::new(part.begin - (b - w.begin) / factor, part.end + (w.end - e) / factor));
                    // only what falls in the asked span
                    let part = part.intersect(span)?;
                    Some(Hap { whole, part, value: h.value, locs: h.locs, scale: h.scale })
                })
                .collect()
        })
        .split_queries()
    }

    /// `f` of the pattern on the last of every `n` cycles.
    #[must_use]
    pub fn last_of(&self, n: i64, mut f: impl FnMut(Pattern) -> Pattern) -> Pattern {
        if n <= 0 {
            return self.clone();
        }
        let mut pats: Vec<Pattern> = (1..n).map(|_| self.clone()).collect();
        pats.push(f(self.clone()));
        Pattern::slowcat_prime(pats)
    }

    /// The pattern as it is on every `n`th cycle (counting from the first), `f` of it on the others' complement.
    #[must_use]
    pub fn every(&self, n: i64, mut f: impl FnMut(Pattern) -> Pattern) -> Pattern {
        if n <= 0 {
            return self.clone();
        }
        let mut pats = vec![f(self.clone())];
        pats.extend((1..n).map(|_| self.clone()));
        Pattern::slowcat_prime(pats)
    }

    /// For each value of `arg`, the pattern `make` builds from it, asked over that value's part: the structure
    /// comes from the inner pattern (Tidal's innerJoin), which is how `fast("<2 4>")` works.
    #[must_use]
    pub fn bind_inner(arg: &Pattern, make: impl Fn(&Value) -> Pattern + Send + Sync + 'static) -> Pattern {
        let arg = arg.clone();
        Pattern::new(move |span| {
            arg.query(span)
                .into_iter()
                .filter(|o| o.whole.is_some())
                .flat_map(|o| {
                    let inner = make(&o.value);
                    inner
                        .query(o.part)
                        .into_iter()
                        .map(|mut h| {
                            h.locs.extend(o.locs.iter().copied());
                            h
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        })
    }

    /// Structure from `self`; each event takes the matching value of `other`, combined by `f`.
    #[must_use]
    pub fn app_left(&self, other: &Pattern, f: impl Fn(&Value, &Value) -> Value + Send + Sync + 'static) -> Pattern {
        let (l, r) = (self.clone(), other.clone());
        Pattern::new(move |span| {
            let mut out = Vec::new();
            for lh in l.query(span) {
                for rh in r.query(lh.whole_or_part()) {
                    if let Some(part) = lh.part.intersect(rh.part) {
                        let mut locs = lh.locs.clone();
                        locs.extend(rh.locs.iter().copied());
                        out.push(Hap { whole: lh.whole, part, value: f(&lh.value, &rh.value), locs, scale: lh.scale.clone().or_else(|| rh.scale.clone()) });
                    }
                }
            }
            out
        })
        .with_steps(self.steps)
    }

    /// Structure from `other`; each of its events takes the matching value of `self`, combined by `f` (Tidal's `|<`).
    #[must_use]
    pub fn app_right(&self, other: &Pattern, f: impl Fn(&Value, &Value) -> Value + Send + Sync + 'static) -> Pattern {
        let (l, r) = (self.clone(), other.clone());
        Pattern::new(move |span| {
            let mut out = Vec::new();
            for rh in r.query(span) {
                for lh in l.query(rh.whole_or_part()) {
                    if let Some(part) = rh.part.intersect(lh.part) {
                        let mut locs = lh.locs.clone();
                        locs.extend(rh.locs.iter().copied());
                        out.push(Hap { whole: rh.whole, part, value: f(&lh.value, &rh.value), locs, scale: lh.scale.clone().or_else(|| rh.scale.clone()) });
                    }
                }
            }
            out
        })
        .with_steps(other.steps)
    }

    /// Structure from both: events where the two overlap (Tidal's `|+|`).
    #[must_use]
    pub fn app_both(&self, other: &Pattern, f: impl Fn(&Value, &Value) -> Value + Send + Sync + 'static) -> Pattern {
        let (l, r) = (self.clone(), other.clone());
        Pattern::new(move |span| {
            let mut out = Vec::new();
            for lh in l.query(span) {
                for rh in r.query(span) {
                    let whole = match (lh.whole, rh.whole) {
                        (Some(a), Some(b)) => match a.intersect(b) {
                            Some(w) => Some(w),
                            None => continue,
                        },
                        _ => None,
                    };
                    if let Some(part) = lh.part.intersect(rh.part) {
                        let mut locs = lh.locs.clone();
                        locs.extend(rh.locs.iter().copied());
                        out.push(Hap { whole, part, value: f(&lh.value, &rh.value), locs, scale: lh.scale.clone().or_else(|| rh.scale.clone()) });
                    }
                }
            }
            out
        })
        .with_steps(match (self.steps, other.steps) { (Some(a), Some(b)) => Some(a.lcm(b)), (a, b) => a.or(b) })
    }

    /// For each onset of `trigger` (where it is true) the pattern starts over from its beginning there (`restart`) or from
    /// the beginning of the cycle (`reset`), for as long as that trigger lasts.
    #[must_use]
    pub fn reset(&self, trigger: &Pattern, restart: bool) -> Pattern {
        let (inner, trig) = (self.clone(), trigger.clone());
        Pattern::new(move |span| {
            let mut out = Vec::new();
            for oh in trig.query(span) {
                let (Some(whole), true) = (oh.whole, truthy(&oh.value)) else { continue };
                let by = if restart { whole.begin } else { whole.begin - whole.begin.sam() };
                for ih in inner.late(by).query(span) {
                    let iw = ih.whole.and_then(|w| w.intersect(whole));
                    if ih.whole.is_some() && iw.is_none() {
                        continue;
                    }
                    if let Some(part) = ih.part.intersect(oh.part) {
                        out.push(Hap { whole: iw, part, ..ih });
                    }
                }
            }
            out
        })
    }

    /// Each event repeated `n` times within its own span.
    #[must_use]
    pub fn ply(&self, n: i64) -> Pattern {
        if n <= 0 {
            return Pattern::silence();
        }
        let p = self.clone();
        Pattern::new(move |span| {
            let mut out = Vec::new();
            for h in p.query(span) {
                let Some(w) = h.whole else {
                    out.push(h);
                    continue;
                };
                let step = (w.end - w.begin) / Frac::int(n);
                for i in 0..n {
                    let piece = Span::new(w.begin + step * Frac::int(i), w.begin + step * Frac::int(i + 1));
                    if let Some(part) = piece.intersect(h.part) {
                        out.push(Hap { whole: Some(piece), part, ..h.clone() });
                    }
                }
            }
            out
        })
    }

    /// Euclid with each hit lasting until the next (no gaps): `euclidLegato`.
    #[must_use]
    pub fn euclid_legato(&self, pulses: i64, steps: i64, rotation: i64) -> Pattern {
        let bits = bjorklund(pulses, steps);
        let Some(first) = bits.iter().position(|b| *b) else { return Pattern::silence() };
        let rotated: Vec<bool> = bits[first..].iter().chain(bits[..first].iter()).copied().collect();
        let text: String = rotated.iter().map(|b| if *b { '1' } else { '0' }).collect();
        let gapless: Vec<(Frac, Pattern)> = text
            .split('1')
            .skip(1)
            .map(|gap| (Frac::int(i64::try_from(gap.len()).unwrap_or(0) + 1), Pattern::pure(Value::Bool(true), Vec::new())))
            .collect();
        let shift = Frac::new(rotation + i64::try_from(first).unwrap_or(0), steps.max(1));
        self.struct_by(&Pattern::timecat(gapless).late(shift))
    }

    /// `self` played where `bools` is true: Tidal's `struct`.
    #[must_use]
    pub fn struct_by(&self, bools: &Pattern) -> Pattern {
        let kept = bools.filter_values(truthy);
        kept.app_left(self, |_, v| v.clone()).with_steps(bools.steps())
    }

    /// Events of `self` kept where `mask` is true; wholes stay as they are, parts are cut to the mask's.
    #[must_use]
    pub fn mask(&self, mask: &Pattern) -> Pattern {
        let (l, m) = (self.clone(), mask.clone());
        Pattern::new(move |span| {
            let mut out = Vec::new();
            for lh in l.query(span) {
                for mh in m.query(lh.part) {
                    if !truthy(&mh.value) {
                        continue;
                    }
                    if let Some(part) = lh.part.intersect(mh.part) {
                        out.push(Hap { part, ..lh.clone() });
                    }
                }
            }
            out
        })
    }

    /// Every event through `f`, which may change it, drop it (None) or leave it as it is.
    #[must_use]
    pub fn map_haps(&self, f: impl Fn(Hap) -> Vec<Hap> + Send + Sync + 'static) -> Pattern {
        let p = self.clone();
        Pattern::new(move |span| p.query(span).into_iter().flat_map(&f).collect())
    }

    #[must_use]
    pub fn filter_values(&self, f: impl Fn(&Value) -> bool + Send + Sync + 'static) -> Pattern {
        let p = self.clone();
        Pattern::new(move |span| p.query(span).into_iter().filter(|h| f(&h.value)).collect())
    }

    /// `k` events spread as evenly as they go over `n` steps, turned `rot` steps.
    #[must_use]
    pub fn euclid(&self, k: i64, n: i64, rot: i64) -> Pattern {
        let bits = bjorklund(k, n);
        if bits.is_empty() {
            return Pattern::silence();
        }
        let len = bits.len() as i64;
        let r = usize::try_from(rot.rem_euclid(len)).unwrap_or(0);
        // the pattern turns later by `rot` steps (Tidal's (3,8,2) is x.x..x..)
        let cut = bits.len() - r;
        let rotated: Vec<bool> = bits[cut..].iter().chain(bits[..cut].iter()).copied().collect();
        let steps: Vec<Pattern> =
            rotated.into_iter().map(|b| if b { Pattern::pure(Value::Bool(true), Vec::new()) } else { Pattern::silence() }).collect();
        self.struct_by(&Pattern::fastcat(steps))
    }
}

/// What a boolean pattern's value means: `x` and 1 are on, 0, `false` and nothing are off.
#[must_use]
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Num(n) => *n != 0.0 && !n.is_nan(),
        Value::Str(s) => !s.is_empty() && &**s != "~",
        Value::Map(_) | Value::List(_) => true,
    }
}

/// Bjorklund's algorithm: `k` onsets over `n` steps as evenly as possible.
#[must_use]
pub fn bjorklund(k: i64, n: i64) -> Vec<bool> {
    if n <= 0 {
        return Vec::new();
    }
    let k = k.clamp(0, n);
    let mut a: Vec<Vec<bool>> = (0..k).map(|_| vec![true]).collect();
    let mut b: Vec<Vec<bool>> = (0..n - k).map(|_| vec![false]).collect();
    while b.len() > 1 && !a.is_empty() {
        let m = a.len().min(b.len());
        let merged: Vec<Vec<bool>> = (0..m).map(|i| a[i].iter().chain(b[i].iter()).copied().collect()).collect();
        let rest: Vec<Vec<bool>> = if a.len() > m { a[m..].to_vec() } else { b[m..].to_vec() };
        a = merged;
        b = rest;
    }
    a.into_iter().chain(b).flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn num(n: f64) -> Value {
        Value::Num(n)
    }

    fn texts(p: &Pattern, b: i64, e: i64) -> Vec<String> {
        let mut v: Vec<String> = p
            .query_arc(Frac::int(b), Frac::int(e))
            .iter()
            .map(|h| format!("{}-{} {}", h.whole_or_part().begin.show(), h.whole_or_part().end.show(), h.value.json()))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn pure_is_once_a_cycle() {
        assert_eq!(texts(&Pattern::pure(num(1.0), vec![]), 0, 2), ["0-1 1", "1-2 1"]);
    }

    #[test]
    fn fastcat_splits_the_cycle() {
        let p = Pattern::fastcat(vec![Pattern::pure(num(1.0), vec![]), Pattern::pure(num(2.0), vec![]), Pattern::pure(num(3.0), vec![])]);
        assert_eq!(texts(&p, 0, 1), ["0-1/3 1", "1/3-2/3 2", "2/3-1 3"]);
    }

    #[test]
    fn slowcat_gives_each_pattern_its_own_time() {
        let p = Pattern::slowcat(vec![Pattern::pure(num(1.0), vec![]), Pattern::pure(num(2.0), vec![])]);
        assert_eq!(texts(&p, 0, 4), ["0-1 1", "1-2 2", "2-3 1", "3-4 2"]);
    }

    #[test]
    fn rev_turns_each_cycle() {
        let p = Pattern::fastcat(vec![Pattern::pure(num(1.0), vec![]), Pattern::pure(num(2.0), vec![])]).rev();
        assert_eq!(texts(&p, 0, 1), ["0-1/2 2", "1/2-1 1"]);
    }

    #[test]
    fn every_applies_on_the_first_of_n() {
        let p = Pattern::pure(num(1.0), vec![]).every(2, |p| p.fmap(|_| num(9.0)));
        assert_eq!(texts(&p, 0, 4), ["0-1 9", "1-2 1", "2-3 9", "3-4 1"]);
    }

    #[test]
    fn euclid_three_eight() {
        let bits: String = bjorklund(3, 8).iter().map(|b| if *b { 'x' } else { '.' }).collect();
        assert_eq!(bits, "x..x..x.");
        let bits: String = bjorklund(5, 8).iter().map(|b| if *b { 'x' } else { '.' }).collect();
        assert_eq!(bits, "x.xx.xx.");
    }

    #[test]
    fn timecat_weights() {
        let p = Pattern::timecat(vec![(Frac::int(3), Pattern::pure(num(1.0), vec![])), (Frac::ONE, Pattern::pure(num(2.0), vec![]))]);
        assert_eq!(texts(&p, 0, 1), ["0-3/4 1", "3/4-1 2"]);
    }
}
