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
