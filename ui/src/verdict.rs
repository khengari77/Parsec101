//! Unit tests: whether a test string did what its expectation says
//! (docs/interface.md, section 4.2). Owned by agent B; used by
//! `panels/tests.rs`.
//!
//! Pure: no Leptos and no browser, so it builds and tests natively.

use trace_contract::{Example, Status};

/// The engine's default `limit`: characters of `show` kept for a value.
pub const DEFAULT_LIMIT: u64 = 200;

/// An expectation, borrowed from `state::Expect` (which lives in the
/// wasm-only state module).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want<'a> {
    /// The parse succeeds.
    Parses,
    /// The parse fails.
    Fails,
    /// The parse succeeds and `show`s this value.
    Shows(&'a str),
}

/// The outcome of one test.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It did what it should.
    Pass,
    /// It didn't; the reason, in words.
    Fail(Reason),
    /// The value was cut at the run's limit, so we can't tell.
    Unknown {
        /// The limit it was cut at.
        limit: u64,
    },
}

/// Why a test failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// It should have parsed (or shown a value) but failed at this code point.
    FailedAt(u64),
    /// It should have failed but parsed.
    Parsed,
    /// It parsed to a different value.
    Different(Diff),
    /// The parser, or `show` of its value, threw: whatever was expected,
    /// this isn't it.
    Threw,
}

/// Where an expected and an actual value first differ, with some context
/// on each side (docs/interface.md, 4.2 "Diff").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diff {
    /// The first code point index where they differ.
    pub at: usize,
    /// The expected value around `at`: (before, from `at`).
    pub expected: (String, String),
    /// The actual value around `at`: (before, from `at`).
    pub actual: (String, String),
    /// Whether text before the window was left out.
    pub cut_before: bool,
}

/// Code points of context on each side of a difference.
const CONTEXT: usize = 12;

impl Verdict {
    /// `ok`, `fail` or `warn`, for `data-status`.
    #[must_use]
    pub fn status(&self) -> &'static str {
        match self {
            Verdict::Pass => "ok",
            Verdict::Fail(_) => "fail",
            Verdict::Unknown { .. } => "warn",
        }
    }

    /// ✓, ✗ or ?.
    #[must_use]
    pub fn mark(&self) -> &'static str {
        match self {
            Verdict::Pass => "\u{2713}",
            Verdict::Fail(_) => "\u{2717}",
            Verdict::Unknown { .. } => "?",
        }
    }

    /// One short line: "pass", "failed at 12", "it parsed", "different value".
    #[must_use]
    pub fn words(&self) -> String {
        match self {
            Verdict::Pass => "pass".into(),
            Verdict::Fail(Reason::FailedAt(o)) => format!("failed at {o}"),
            Verdict::Fail(Reason::Parsed) => "it parsed".into(),
            Verdict::Fail(Reason::Different(d)) => format!("different value at character {}", d.at),
            Verdict::Fail(Reason::Threw) => "threw an exception".into(),
            Verdict::Unknown { limit } => format!("value cut at the limit ({limit}); raise the limit"),
        }
    }
}

/// Evaluates `want` against the example's result. `limit` is the run's
/// value limit (`None`: the engine default).
#[must_use]
pub fn evaluate(want: Want<'_>, example: &Example, limit: Option<u64>) -> Verdict {
    let failed_at = || Reason::FailedAt(example.error.as_ref().map_or(example.consumed, |e| e.offset));
    match (want, example.status) {
        (Want::Parses, Status::Ok) | (Want::Fails, Status::Fail) => Verdict::Pass,
        (Want::Parses | Want::Shows(_), Status::Fail) => Verdict::Fail(failed_at()),
        (Want::Fails, Status::Ok) => Verdict::Fail(Reason::Parsed),
        (_, Status::Exception) => Verdict::Fail(Reason::Threw),
        (Want::Shows(expected), Status::Ok) => {
            let actual = example.value.as_deref().unwrap_or("");
            if actual == expected {
                return Verdict::Pass;
            }
            let limit = limit.unwrap_or(DEFAULT_LIMIT);
            if is_cut(actual, Some(limit)) && expected.starts_with(&actual[..actual.len() - 3]) {
                return Verdict::Unknown { limit };
            }
            Verdict::Fail(Reason::Different(diff(expected, actual)))
        }
    }
}

/// Whether `value` was cut at the run's `limit` (`None`: the engine
/// default; 0: no limit). The engine keeps `limit` code points and adds
/// `...`, so a cut value ends in `...` and is longer than `limit`; one that
/// fits is never cut, whatever it ends in.
#[must_use]
pub fn is_cut(value: &str, limit: Option<u64>) -> bool {
    let limit = limit.unwrap_or(DEFAULT_LIMIT);
    limit > 0 && value.ends_with("...") && u64::try_from(value.chars().count()).unwrap_or(u64::MAX) > limit
}

/// Whether a success's whole value is past what a share link keeps of an
/// expected value ([`MAX_TEXT_BYTES`](crate::permalink::MAX_TEXT_BYTES)),
/// so [`fill`] expects it only to parse.
#[must_use]
pub fn too_long(example: &Example, limit: Option<u64>) -> bool {
    match (example.status, example.value.as_deref()) {
        (Status::Ok, Some(v)) => !is_cut(v, limit) && v.len() > crate::permalink::MAX_TEXT_BYTES,
        _ => false,
    }
}

/// The expectation that "Fill from current results" writes (4.3): a failure
/// expects to fail, a success expects its value, or only to parse when the
/// value was cut or is [`too_long`]. An exception gives none: it is no
/// result to keep, so the example keeps the expectation it had.
#[must_use]
pub fn fill(example: &Example, limit: Option<u64>) -> Option<Want<'_>> {
    Some(match (example.status, example.value.as_deref()) {
        (Status::Fail, _) => Want::Fails,
        (Status::Ok, Some(v)) if !is_cut(v, limit) && !too_long(example, limit) => Want::Shows(v),
        (Status::Ok, _) => Want::Parses,
        (Status::Exception, _) => return None,
    })
}

/// Where `expected` and `actual` first differ.
#[must_use]
pub fn diff(expected: &str, actual: &str) -> Diff {
    let e: Vec<char> = expected.chars().collect();
    let a: Vec<char> = actual.chars().collect();
    let at = e.iter().zip(&a).take_while(|(x, y)| x == y).count();
    let from = at.saturating_sub(CONTEXT);
    let window = |cs: &[char]| {
        let before: String = cs[from.min(cs.len())..at.min(cs.len())].iter().collect();
        let after: String = cs[at.min(cs.len())..(at + CONTEXT).min(cs.len())].iter().collect();
        (before, after)
    };
    Diff { at, expected: window(&e), actual: window(&a), cut_before: from > 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trace_contract::{ParseError, Status};

    fn ok(value: &str) -> Example {
        serde_json::from_value(serde_json::json!({
            "input": "x", "status": "ok", "value": value, "consumed": 1, "spans": [], "attempts": [],
            "error": null, "truncated": false
        }))
        .unwrap()
    }

    fn fail(offset: u64) -> Example {
        let mut e = ok("");
        e.status = Status::Fail;
        e.value = None;
        e.error = Some(ParseError {
            offset,
            line: 1,
            column: i64::try_from(offset).unwrap() + 1,
            rendered: String::new(),
            expected: vec![],
            unexpected: vec![],
            messages: vec![],
        });
        e
    }

    #[test]
    fn a_value_is_cut_only_past_the_limit() {
        // The engine keeps `limit` code points and adds "...".
        assert!(is_cut(&format!("{}...", "x".repeat(5)), Some(5)));
        // Exactly `limit` code points that happen to end in "...": not cut.
        assert!(!is_cut("ab...", Some(5)));
        // 0 is no limit: nothing is cut.
        assert!(!is_cut("abc...", Some(0)));
        assert!(!is_cut(&format!("{}...", "x".repeat(300)), Some(0)));
        assert_eq!(
            evaluate(Want::Shows("abcdefgh"), &ok("abc..."), Some(0)),
            Verdict::Fail(Reason::Different(diff("abcdefgh", "abc...")))
        );
        // None: the engine default.
        assert!(is_cut(&format!("{}...", "x".repeat(200)), None));
        assert!(!is_cut(&format!("{}...", "x".repeat(197)), None));
    }

    #[test]
    fn parses_and_fails() {
        assert_eq!(evaluate(Want::Parses, &ok("1"), None), Verdict::Pass);
        assert_eq!(evaluate(Want::Parses, &fail(3), None), Verdict::Fail(Reason::FailedAt(3)));
        assert_eq!(evaluate(Want::Fails, &fail(0), None), Verdict::Pass);
        assert_eq!(evaluate(Want::Fails, &ok("1"), None), Verdict::Fail(Reason::Parsed));
        assert_eq!(evaluate(Want::Shows("1"), &fail(2), None), Verdict::Fail(Reason::FailedAt(2)));
    }

    #[test]
    fn shows_compares_the_value() {
        assert_eq!(evaluate(Want::Shows("JNull"), &ok("JNull"), None), Verdict::Pass);
        let Verdict::Fail(Reason::Different(d)) =
            evaluate(Want::Shows("JObject [ ]"), &ok("JObject [(\"a\",JNumber 1.0)]"), None)
        else {
            panic!("expected a difference")
        };
        assert_eq!(d.at, 9);
        assert_eq!(d.expected, ("JObject [".into(), " ]".into()));
        assert_eq!(d.actual, ("JObject [".into(), "(\"a\",JNumber".into()));
        assert!(!d.cut_before);
    }

    #[test]
    fn a_cut_value_is_unknown() {
        let long: String = "a".repeat(20);
        // What the engine prints at limit 10: 10 code points, then "...".
        let cut = format!("{}...", &long[..10]);
        assert_eq!(evaluate(Want::Shows(&long), &ok(&cut), Some(10)), Verdict::Unknown { limit: 10 });
        // Shorter than the limit: a real difference.
        assert!(matches!(evaluate(Want::Shows(&long), &ok(&cut), Some(50)), Verdict::Fail(_)));
        // A different head: a real difference.
        assert!(matches!(evaluate(Want::Shows("bbbbbbbbbbbbbb"), &ok(&cut), Some(10)), Verdict::Fail(_)));
    }

    fn threw() -> Example {
        let mut e = ok("");
        e.status = Status::Exception;
        e.value = None;
        e.exception = Some("boom".into());
        e
    }

    #[test]
    fn fill_takes_the_results() {
        assert_eq!(fill(&fail(1), None), Some(Want::Fails));
        assert_eq!(fill(&ok("JNull"), None), Some(Want::Shows("JNull")));
        let cut = format!("{}...", "a".repeat(10));
        assert_eq!(fill(&ok(&cut), Some(10)), Some(Want::Parses));
        assert_eq!(fill(&threw(), None), None, "an exception keeps the expectation");
    }

    #[test]
    fn fill_keeps_no_value_a_share_link_could_not() {
        use crate::permalink::MAX_TEXT_BYTES;
        let full = "a".repeat(MAX_TEXT_BYTES);
        assert_eq!(fill(&ok(&full), None), Some(Want::Shows(&full)));
        assert!(!too_long(&ok(&full), None));
        let past = "a".repeat(MAX_TEXT_BYTES + 1);
        assert_eq!(fill(&ok(&past), None), Some(Want::Parses), "past the cap it only expects to parse");
        assert!(too_long(&ok(&past), None));
        let cut = format!("{past}...");
        assert!(
            !too_long(&ok(&cut), Some(u64::try_from(MAX_TEXT_BYTES).unwrap() + 1)),
            "a cut value is no value to keep"
        );
        assert!(!too_long(&fail(1), None));
    }

    #[test]
    fn an_exception_fails_every_expectation() {
        for want in [Want::Parses, Want::Fails, Want::Shows("")] {
            assert_eq!(evaluate(want, &threw(), None), Verdict::Fail(Reason::Threw));
        }
        assert_eq!(Verdict::Fail(Reason::Threw).words(), "threw an exception");
    }

    #[test]
    fn diff_counts_code_points() {
        let d = diff("😀😀b", "😀😀c");
        assert_eq!(d.at, 2);
        assert_eq!(d.expected, ("😀😀".into(), "b".into()));
    }
}
