//! Windowed lists: of a long list of rows of one fixed height, which rows to
//! put in the DOM, where to scroll to show one, and each row's place among
//! its siblings for ARIA (the browser can't count rows that aren't there).
//! The debugger's timeline and the span tree use it (`panels::windowed`).
//! Pure, so `cargo test -p ui` checks it natively.

use std::collections::HashMap;
use std::ops::Range;

/// The rows to draw: those that meet the viewport, and `overscan` more on
/// each side so a fast scroll doesn't show a gap before the next frame.
/// `top` is the viewport's top from the list's top (negative while the list
/// starts below it), `height` its height, `row` a row's height. A viewport
/// not yet measured (height 0) still gets `overscan` rows from `top`.
pub fn visible(top: f64, height: f64, row: f64, len: usize, overscan: usize) -> Range<usize> {
    if row.is_nan() || row <= 0.0 || len == 0 {
        return 0..0;
    }
    let finite = |x: f64| if x.is_finite() { x } else { 0.0 };
    let (top, height) = (finite(top), finite(height).max(0.0));
    // `as` saturates, and a row above the list's top is row 0.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to 0..=len")]
    let index = |rows: f64| (rows.max(0.0) as usize).min(len);
    let first = index((top / row).floor());
    let end = index(((top + height) / row).ceil()).max(first);
    first.saturating_sub(overscan)..end.saturating_add(overscan).min(len)
}

/// Where the viewport's top must go for row `k` to be wholly in view, by
/// the least scroll (block: nearest), or `None` when it already is. A row
/// taller than the viewport is shown from its top.
pub fn reveal(top: f64, height: f64, row: f64, k: usize) -> Option<f64> {
    let y = k as f64 * row;
    if row > height {
        (y != top).then_some(y)
    } else if y < top {
        Some(y)
    } else if y + row > top + height {
        Some(y + row - height)
    } else {
        None
    }
}

/// The heights of a list's rows when they differ (sentences that wrap):
/// each drawn row's as measured, and for the rest the median of those
/// (`guess` before any), with their running sums, so the rows not drawn
/// still take about their room.
#[derive(Clone, Debug, PartialEq)]
pub struct Heights {
    guess: f64,
    measured: Vec<Option<f64>>,
    /// `tops[k]` is row `k`'s top; `tops[len]` the list's height.
    tops: Vec<f64>,
}

impl Heights {
    /// `len` rows, none measured, each guessed `guess` high.
    #[must_use]
    pub fn new(len: usize, guess: f64) -> Self {
        let mut h = Self { guess, measured: vec![None; len], tops: Vec::new() };
        h.sum();
        h
    }

    fn sum(&mut self) {
        // The median, not the mean: one sentence thousands of pixels high
        // in the first screenful would double the guessed height of the
        // rest, and the list would shrink by half under the scroll as more
        // were measured.
        let mut seen: Vec<f64> = self.measured.iter().flatten().copied().collect();
        let n = seen.len();
        let guess = if n == 0 {
            self.guess
        } else {
            let (low, &mut mid, _) = seen.select_nth_unstable_by(n / 2, f64::total_cmp);
            if n % 2 == 1 { mid } else { f64::midpoint(low.iter().copied().fold(f64::MIN, f64::max), mid) }
        };
        self.tops.clear();
        self.tops.push(0.0);
        let mut at = 0.0;
        for h in &self.measured {
            at += h.unwrap_or(guess);
            self.tops.push(at);
        }
    }

    /// Records drawn rows' heights, `(row, height)`; whether any changed by
    /// half a pixel or more (layout rounds). A height of 0 is a row not laid
    /// out (its section folded), not a measure.
    pub fn measure(&mut self, rows: impl IntoIterator<Item = (usize, f64)>) -> bool {
        let mut changed = false;
        for (k, h) in rows {
            if let Some(m) = self.measured.get_mut(k)
                && h.is_finite()
                && h > 0.0
                && m.is_none_or(|old| (old - h).abs() >= 0.5)
            {
                *m = Some(h);
                changed = true;
            }
        }
        if changed {
            self.sum();
        }
        changed
    }

    /// Row `k`'s top; the list's height for `k` past the end.
    #[must_use]
    pub fn top(&self, k: usize) -> f64 {
        self.tops[k.min(self.measured.len())]
    }

    /// The rows to draw, as [`visible`] picks them for rows of one height.
    #[must_use]
    pub fn visible(&self, top: f64, height: f64, overscan: usize) -> Range<usize> {
        let len = self.measured.len();
        let finite = |x: f64| if x.is_finite() { x } else { 0.0 };
        let (top, height) = (finite(top), finite(height).max(0.0));
        // The first row whose bottom is below the viewport's top, and the
        // first whose top is at or past its bottom.
        let first = self.tops[1..].partition_point(|&b| b <= top);
        let end = self.tops[..len].partition_point(|&t| t < top + height).max(first);
        first.saturating_sub(overscan)..end.saturating_add(overscan).min(len)
    }
}

/// Each row's `(aria-posinset, aria-setsize)`, for a tree drawn as a flat
/// list of rows with levels: a row's siblings are the rows at its level
/// under the same parent, the nearest row above it at a lower level. This
/// is what the browser counts from the DOM when every row is there.
pub fn tree_positions(levels: &[usize]) -> Vec<(usize, usize)> {
    // The rows that can still be a parent, levels rising; a sibling set is
    // (parent row + 1, or 0 at the top; level).
    let mut open: Vec<usize> = Vec::new();
    let mut count: HashMap<(usize, usize), usize> = HashMap::new();
    let mut sets = Vec::with_capacity(levels.len());
    let mut out = Vec::with_capacity(levels.len());
    for (r, &level) in levels.iter().enumerate() {
        while open.last().is_some_and(|&p| levels[p] >= level) {
            open.pop();
        }
        let set = (open.last().map_or(0, |&p| p + 1), level);
        let n = count.entry(set).or_insert(0);
        *n += 1;
        out.push((*n, 0));
        sets.push(set);
        open.push(r);
    }
    for (o, set) in out.iter_mut().zip(&sets) {
        o.1 = count[set];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: f64 = 26.0;

    #[test]
    fn the_rows_in_view_and_the_overscan() {
        // Rows 10 to 13 meet a 100 px viewport at 260 px (row 13 in part).
        assert_eq!(visible(260.0, 100.0, H, 2_000, 0), 10..14);
        assert_eq!(visible(260.0, 100.0, H, 2_000, 5), 5..19);
        // A row that only touches the viewport's bottom edge is not in view.
        assert_eq!(visible(0.0, 52.0, H, 2_000, 0), 0..2);
    }

    #[test]
    fn the_window_stays_inside_the_list() {
        assert_eq!(visible(0.0, 1_000.0, H, 5, 10), 0..5);
        assert_eq!(visible(-500.0, 600.0, H, 2_000, 0), 0..4);
        // The list wholly below or above the viewport: only the overscan
        // next to it, so a scroll towards it has rows ready.
        assert_eq!(visible(-500.0, 100.0, H, 2_000, 3), 0..3);
        assert_eq!(visible(1e9, 100.0, H, 2_000, 3), 1_997..2_000);
        assert_eq!(visible(0.0, 100.0, H, 0, 3), 0..0);
    }

    #[test]
    fn an_unmeasured_viewport_still_draws_some_rows() {
        assert_eq!(visible(0.0, 0.0, H, 2_000, 10), 0..10);
        assert_eq!(visible(f64::NAN, f64::NAN, H, 2_000, 10), 0..10);
        assert_eq!(visible(0.0, 100.0, 0.0, 2_000, 10), 0..0);
    }

    #[test]
    fn fifty_thousand_rows_draw_a_screenful() {
        let r = visible(26.0 * 30_000.0, 800.0, H, 50_000, 10);
        assert_eq!(r, 29_990..30_041);
        assert!(r.len() < 60);
    }

    #[test]
    fn reveal_scrolls_the_least_way() {
        // In view: no scroll.
        assert_eq!(reveal(260.0, 104.0, H, 11), None);
        assert_eq!(reveal(260.0, 104.0, H, 10), None);
        assert_eq!(reveal(260.0, 104.0, H, 13), None);
        // Above: its top at the viewport's top.
        assert_eq!(reveal(260.0, 104.0, H, 9), Some(234.0));
        // Below (row 14 ends at 390 > 364): its bottom at the viewport's.
        assert_eq!(reveal(260.0, 104.0, H, 14), Some(286.0));
        assert_eq!(reveal(0.0, 104.0, H, 1_999), Some(52_000.0 - 104.0));
        // Partly cut at the top.
        assert_eq!(reveal(270.0, 104.0, H, 10), Some(260.0));
    }

    #[test]
    fn reveal_a_row_taller_than_the_viewport_from_its_top() {
        assert_eq!(reveal(0.0, 10.0, H, 3), Some(78.0));
        assert_eq!(reveal(78.0, 10.0, H, 3), None);
    }

    #[test]
    fn rows_of_one_guessed_height_window_as_fixed_rows_do() {
        let h = Heights::new(2_000, H);
        for (top, height, over) in [(260.0, 100.0, 0), (260.0, 100.0, 5), (0.0, 52.0, 0), (-500.0, 600.0, 0)]
        {
            assert_eq!(h.visible(top, height, over), visible(top, height, H, 2_000, over), "{top} {height}");
        }
        assert_eq!(h.visible(1e9, 100.0, 3), 1_997..2_000);
        assert_eq!(h.visible(0.0, 0.0, 10), 0..10);
        assert_eq!(Heights::new(0, H).visible(0.0, 100.0, 3), 0..0);
        assert_eq!((h.top(3), h.top(2_000), h.top(usize::MAX)), (78.0, 52_000.0, 52_000.0));
    }

    #[test]
    fn measured_rows_move_the_ones_after_them() {
        let mut h = Heights::new(10, 20.0);
        // Rows 0 and 1 are 50 and 30 high: row 2 starts at 80, and the
        // others are guessed at their median, 40.
        assert!(h.measure([(0, 50.0), (1, 30.0)]));
        assert_eq!((h.top(1), h.top(2), h.top(3), h.top(10)), (50.0, 80.0, 120.0, 400.0));
        // 79 px down, row 1 is still in view; at 80 it is not.
        assert_eq!(h.visible(79.0, 1.0, 0), 1..2);
        assert_eq!(h.visible(80.0, 1.0, 0), 2..3);
        // Nothing new: no change, so nothing to draw again.
        assert!(!h.measure([(0, 50.2), (1, 30.0)]));
        // A row not laid out, or past the end, is not a measure.
        assert!(!h.measure([(2, 0.0), (3, f64::NAN), (99, 10.0)]));
        assert!(h.measure([(1, 31.0)]));
        assert_eq!(h.top(2), 81.0);
    }

    #[test]
    fn one_tall_row_does_not_stretch_the_rest() {
        // The first screenful of a long trace's explanation holds the one
        // sentence that lists the matched array, thousands of pixels high.
        let mut h = Heights::new(15_000, 36.0);
        h.measure((0..10).map(|k| (k, if k == 3 { 3_770.0 } else { 40.0 })));
        assert_eq!(h.top(usize::MAX), 9.0 * 40.0 + 3_770.0 + 14_990.0 * 40.0);
    }

    #[test]
    fn fifty_thousand_sentences_draw_a_screenful() {
        let mut h = Heights::new(50_000, 32.0);
        h.measure((0..40).map(|k| (k, if k % 2 == 0 { 24.0 } else { 56.0 })));
        let r = h.visible(40.0 * 30_000.0, 800.0, 10);
        assert!(r.len() < 60, "{r:?}");
        assert!(h.top(r.start) <= 40.0 * 30_000.0 && h.top(r.end) >= 40.0 * 30_000.0 + 800.0);
    }

    #[test]
    fn siblings_share_a_parent_and_a_level() {
        // a        (1 of 2)
        //   b      (1 of 2)
        //     c    (1 of 1)
        //   d      (2 of 2)
        // e        (2 of 2)
        assert_eq!(tree_positions(&[0, 1, 2, 1, 0]), vec![(1, 2), (1, 2), (1, 1), (2, 2), (2, 2)]);
    }

    #[test]
    fn children_of_different_parents_are_counted_apart() {
        // a, its b and c; d, its e: b and e are at one level, not siblings.
        assert_eq!(tree_positions(&[0, 1, 1, 0, 1]), vec![(1, 2), (1, 2), (2, 2), (2, 2), (1, 1)]);
    }

    #[test]
    fn a_jump_of_two_levels_has_the_row_above_as_its_parent() {
        assert_eq!(tree_positions(&[0, 2, 2, 1]), vec![(1, 1), (1, 2), (2, 2), (1, 1)]);
        assert_eq!(tree_positions(&[]), vec![]);
    }

    #[test]
    fn a_flat_list_of_fifty_thousand() {
        let p = tree_positions(&vec![0; 50_000]);
        assert_eq!(p[0], (1, 50_000));
        assert_eq!(p[49_999], (50_000, 50_000));
    }
}
