//! A span of time in cycles: [begin, end).

use crate::frac::Frac;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub begin: Frac,
    pub end: Frac,
}

impl Span {
    #[must_use]
    pub fn new(begin: Frac, end: Frac) -> Span {
        Span { begin, end }
    }

    /// The span cut at every cycle boundary (a zero-length span stays one piece).
    #[must_use]
    pub fn cycles(self) -> Vec<Span> {
        if self.begin == self.end {
            return vec![self];
        }
        let mut out = Vec::new();
        let mut b = self.begin;
        while b < self.end {
            let e = b.next_sam().min(self.end);
            out.push(Span::new(b, e));
            b = e;
        }
        out
    }

    #[must_use]
    pub fn map(self, f: impl Fn(Frac) -> Frac) -> Span {
        Span::new(f(self.begin), f(self.end))
    }

    /// Where both overlap, or None. A zero-length result is kept only when it is inside (a point query).
    #[must_use]
    pub fn intersect(self, o: Span) -> Option<Span> {
        let b = self.begin.max(o.begin);
        let e = self.end.min(o.end);
        if b > e {
            return None;
        }
        if b == e {
            // touching ends are no overlap, unless one of them is itself a point
            if b == self.end && self.begin < self.end || b == o.end && o.begin < o.end {
                return None;
            }
        }
        Some(Span::new(b, e))
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_are_cut_at_boundaries() {
        let s = Span::new(Frac::new(1, 2), Frac::new(5, 2));
        let c = s.cycles();
        assert_eq!(c.len(), 3);
        assert_eq!(c[0], Span::new(Frac::new(1, 2), Frac::ONE));
        assert_eq!(c[2], Span::new(Frac::int(2), Frac::new(5, 2)));
    }

    #[test]
    fn touching_spans_do_not_intersect() {
        let a = Span::new(Frac::ZERO, Frac::ONE);
        let b = Span::new(Frac::ONE, Frac::int(2));
        assert_eq!(a.intersect(b), None);
        assert!(a.intersect(Span::new(Frac::new(1, 2), Frac::int(2))).is_some());
    }
}
