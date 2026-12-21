//! Kani proofs for [`SpanIndex`]: for every list of up to four spans with
//! any depths, building the index and walking it neither panics nor
//! indexes out of bounds, every loop ends, and the index is the tree the
//! docs define. Run with `cargo kani -p trace-contract`, one harness at a
//! time on a small machine (docs/ci.md, "Kani proofs").
//!
//! Nothing here bounds the stack: the index and its walkers are loops, so
//! the stack they use doesn't grow with the list; this checks they are
//! right. `tests/spans.rs` covers long lists.

use crate::{Span, SpanIndex};

/// Every list of `L` spans, with any depths: building the index and
/// walking it doesn't panic, every loop ends, and the answers are the tree
/// by definition.
///
/// Each depth is below `L`. That loses no case: the index only compares
/// depths with `<`, never adds to them, so replacing every depth by its
/// rank among the list's depths (at most `L` values, so ranks `0..L`)
/// changes no answer. One harness per length: a list whose length the
/// solver doesn't know ran it out of memory.
fn check<const L: usize>() {
    let spans: [Span; L] = core::array::from_fn(|_| {
        let depth: u8 = kani::any();
        kani::assume(usize::from(depth) < L);
        Span { name: String::new(), start: 0, end: 0, depth: u32::from(depth) }
    });
    let index = SpanIndex::new(&spans);
    assert_eq!(index.len(), L);
    let depths = index.depths();
    // Out of range is answered, not a panic.
    assert_eq!(index.parent(L), None);
    assert_eq!(index.end(L), L);
    assert!(index.lineage(L).is_empty());
    assert_eq!(index.children(L).count(), 0);

    let i: usize = kani::any();
    kani::assume(i < L);
    let d = spans[i].depth;

    // The parent: the nearest span before with a smaller depth.
    match index.parent(i) {
        Some(p) => {
            assert!(p < i && spans[p].depth < d);
            for k in p + 1..i {
                assert!(spans[k].depth >= d);
            }
            assert!(i < index.end(p));
            assert_eq!(depths[i], depths[p] + 1);
        }
        None => {
            for k in 0..i {
                assert!(spans[k].depth >= d);
            }
            assert_eq!(depths[i], 0);
        }
    }

    // The subtree: up to the next span not deeper.
    let e = index.end(i);
    assert!(i < e && e <= L);
    for k in i + 1..e {
        assert!(spans[k].depth > d);
    }
    assert!(e == L || spans[e].depth <= d);

    // The children: exactly the spans whose parent is `i`, in order.
    let mut want = (0..L).filter(|&k| index.parent(k) == Some(i));
    for c in index.children(i) {
        assert_eq!(want.next(), Some(c));
    }
    assert_eq!(want.next(), None);

    // The roots: exactly the spans with no parent, in order.
    let mut want = (0..L).filter(|&k| index.parent(k).is_none());
    for r in index.roots() {
        assert_eq!(want.next(), Some(r));
    }
    assert_eq!(want.next(), None);

    // The lineage: from a root down to `i`, a parent each step.
    let line = index.lineage(i);
    assert_eq!(line.len(), depths[i] + 1);
    assert_eq!(index.parent(line[0]), None);
    assert_eq!(line[line.len() - 1], i);
    for k in 1..line.len() {
        assert_eq!(index.parent(line[k]), Some(line[k - 1]));
    }
}

macro_rules! lengths {
    ($($name:ident: $len:literal, $unwind:literal;)*) => {$(
        #[kani::proof]
        #[kani::unwind($unwind)]
        fn $name() {
            check::<$len>();
        }
    )*};
}

lengths! {
    one_span: 1, 3;
    two_spans: 2, 4;
    three_spans: 3, 5;
    four_spans: 4, 6;
}

/// No spans: nothing to answer, and nothing panics.
#[kani::proof]
fn no_spans() {
    let index = SpanIndex::new(&[]);
    assert!(index.is_empty());
    assert_eq!(index.roots().count(), 0);
    assert_eq!(index.parent(0), None);
    assert_eq!(index.end(0), 0);
    assert!(index.lineage(0).is_empty());
}
