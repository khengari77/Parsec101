//! The loop invariant of [`SpanIndex::new`] (its doc, "Why it is right"),
//! checked after every span it reads, against the definitions computed the
//! slow way. The written proof says the invariant holds for every length;
//! this checks the code is the code the proof is about.

use crate::{Span, SpanIndex};

fn span(depth: u32) -> Span {
    Span { name: String::new(), start: 0, end: 0, depth }
}

fn spans(depths: impl IntoIterator<Item = u32>) -> Vec<Span> {
    depths.into_iter().map(span).collect()
}

/// For each span, the nearest span before it with a smaller depth.
fn parents_by_definition(spans: &[Span]) -> Vec<Option<usize>> {
    (0..spans.len()).map(|i| (0..i).rev().find(|&j| spans[j].depth < spans[i].depth)).collect()
}

/// For each span, the first span after it whose depth is not greater, or
/// the length.
fn ends_by_definition(spans: &[Span]) -> Vec<usize> {
    let n = spans.len();
    (0..n).map(|k| (k + 1..n).find(|&j| spans[j].depth <= spans[k].depth).unwrap_or(n)).collect()
}

/// Builds the index of `spans`, checking (1) to (4) at every step.
fn check(spans: &[Span]) {
    let n = spans.len();
    let want_parent = parents_by_definition(spans);
    let want_end = ends_by_definition(spans);
    let mut steps = 0;
    let index = SpanIndex::build(spans, |i, open, parent, end| {
        assert_eq!(i, steps, "a step was skipped");
        steps += 1;
        // (1) Every span in k + 1..i is deeper than k exactly when k's end
        // is at i or later.
        let want_open: Vec<usize> = (0..i).filter(|&k| want_end[k] >= i).collect();
        assert_eq!(open, want_open.as_slice(), "(1) after {i} spans of {spans:?}");
        // (2)
        assert!(
            open.windows(2).all(|w| spans[w[0]].depth < spans[w[1]].depth),
            "(2) after {i} spans: {open:?}"
        );
        for k in 0..i {
            assert_eq!(parent[k], want_parent[k], "(3) span {k} after {i} spans");
            let want = if want_end[k] >= i { n } else { want_end[k] };
            assert_eq!(end[k], want, "(4) span {k} after {i} spans");
        }
    });
    assert_eq!(steps, n + 1, "the base case and one step per span");
    for k in 0..n {
        assert_eq!(index.parent(k), want_parent[k]);
        assert_eq!(index.end(k), want_end[k]);
    }
}

/// A small deterministic generator (xorshift), so the test needs no crate.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        u32::try_from(self.0 % u64::from(n)).unwrap_or(0)
    }
}

/// Depths as the harness writes them: 0 first, then at most one deeper
/// than the span before.
fn well_formed(rng: &mut Rng, n: usize) -> Vec<Span> {
    let mut prev = 0;
    spans((0..n).map(|i| {
        prev = if i == 0 { 0 } else { rng.below(prev + 2) };
        prev
    }))
}

#[test]
fn the_invariant_holds_after_every_span_of_short_lists() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for case in 0..3000 {
        let n = usize::try_from(rng.below(24)).unwrap_or(0);
        let list = if case % 3 == 0 {
            // Depths that jump and fall anyhow.
            spans((0..n).map(|_| rng.below(6)))
        } else {
            well_formed(&mut rng, n)
        };
        check(&list);
    }
}

#[test]
fn the_invariant_holds_after_every_span_of_long_lists() {
    const N: u32 = 3000;
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let shapes: [(&str, Vec<Span>); 7] = [
        ("nested", spans(0..N)),
        ("flat", spans((0..N).map(|_| 0))),
        ("zigzag", spans((0..N).map(|d| d % 2))),
        ("falling", spans((0..N).rev())),
        ("mountain", spans((0..N / 2).chain((0..N / 2).rev()))),
        ("teeth", spans((0..N).map(|d| d % 50))),
        ("random", well_formed(&mut rng, 3000)),
    ];
    for (name, list) in &shapes {
        let run = std::panic::catch_unwind(|| check(list));
        assert!(run.is_ok(), "shape {name}");
    }
}
