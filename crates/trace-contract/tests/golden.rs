//! Every golden file in `parsec-traced/golden/` (written by `ci/golden.sh`
//! under GHC) decodes with the contract's types, re-encodes to the same
//! JSON value, and keeps the rules the types can't state.

use std::path::{Path, PathBuf};

use std::collections::HashSet;

use trace_contract::{Attempt, Event, Example, Span, SpanIndex, Status, TraceDoc};

fn golden_files() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../parsec-traced/golden");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files
}

/// The flat spans are a forest in input order: a span's depth is the
/// number of spans around it, siblings don't overlap, and children lie
/// within their parent.
fn spans_ok(spans: &[Span], hi: u64, at: &str) {
    let index = SpanIndex::new(spans);
    let depths = index.depths();
    let mut seen = 0;
    // (the siblings, the range they must lie in)
    let mut todo: Vec<(Vec<usize>, u64, u64)> = vec![(index.roots().collect(), 0, hi)];
    while let Some((sibs, lo, hi)) = todo.pop() {
        let mut prev = lo;
        for i in sibs {
            let s = &spans[i];
            seen += 1;
            assert_eq!(
                s.depth as usize, depths[i],
                "{at}: span {i} {s:?}: depth is not the number of spans around it"
            );
            assert!(
                prev <= s.start && s.start <= s.end && s.end <= hi,
                "{at}: span {s:?} outside [{prev}, {hi}]"
            );
            todo.push((index.children(i).collect(), s.start, s.end));
            prev = s.end;
        }
    }
    assert_eq!(seen, spans.len(), "{at}: the tree doesn't hold every span once");
}

fn example_ok(e: &Example, at: &str) {
    match e.status {
        Status::Ok => assert!(e.value.is_some() && e.error.is_none(), "{at}: ok needs a value and no error"),
        Status::Fail => {
            assert!(e.value.is_none() && e.error.is_some(), "{at}: fail needs an error and no value")
        }
        Status::Exception => {
            assert!(e.value.is_none() && e.error.is_none(), "{at}: an exception has no value and no error");
            let text = e.exception.as_deref().unwrap_or_else(|| panic!("{at}: an exception needs its text"));
            assert!(text.chars().count() <= 2003, "{at}: exception text over 2000 code points");
            if e.attempts.is_empty() {
                assert!(
                    e.consumed == 0 && e.spans.is_empty() && !e.truncated,
                    "{at}: a lost trace is all empty"
                );
            }
        }
    }
    assert_eq!(
        e.exception.is_some(),
        e.status == Status::Exception,
        "{at}: exception text without the status"
    );
    let len = e.input.chars().count() as u64;
    assert!(e.consumed <= len, "{at}: consumed {} > length {len}", e.consumed);
    if let Some(err) = &e.error {
        assert!(err.offset <= len, "{at}: error offset past the input");
    }
    if e.status == Status::Fail {
        assert!(e.spans.is_empty(), "{at}: spans on a failed parse");
    }
    spans_ok(&e.spans, e.consumed, at);
    for a in &e.attempts {
        assert_eq!(a.end.is_some(), a.ev.has_end(), "{at}: {a:?}");
        if let Some(end) = a.end {
            assert!(a.at <= end && end <= len, "{at}: {a:?}");
        }
    }
    attempts_nest(e, at);
}

/// Labels nest. Every `enter` is closed by an `ok` or a failure with the
/// same label, `at` and depth. Rewinds, commits and token events sit at
/// the depth of the labels open around them. Rewinds and commits name the
/// innermost of those labels. Every label is closed, unless the trace is
/// truncated.
fn attempts_nest(e: &Example, at: &str) {
    let mut open: Vec<&Attempt> = Vec::new();
    for (i, a) in e.attempts.iter().enumerate() {
        let at = format!("{at} attempt {i} {a:?}");
        let height = open.len() as u32;
        match (a.ev, a.token) {
            (Event::Enter, true) => panic!("{at}: a token event never enters"),
            (Event::Enter, false) => {
                assert_eq!(a.depth, height, "{at}: depth is not the number of open labels");
                open.push(a);
            }
            (Event::Ok | Event::FailEmpty | Event::FailConsumed, false) => {
                let enter = open.pop().unwrap_or_else(|| panic!("{at}: closes no label"));
                assert!(
                    enter.label == a.label && enter.at == a.at && enter.depth == a.depth,
                    "{at}: closes {enter:?}"
                );
            }
            (Event::Rewind | Event::Commit, true) => panic!("{at}: a token event never rewinds or commits"),
            (ev, _) => {
                assert_eq!(a.depth, height, "{at}: depth is not the number of open labels");
                if matches!(ev, Event::Rewind | Event::Commit) {
                    let inner = open.last().map_or("", |o| o.label.as_str());
                    assert_eq!(a.label, inner, "{at}: not the innermost label");
                }
            }
        }
    }
    assert!(open.is_empty() || e.truncated, "{at}: labels left open: {open:?}");
}

/// What one golden file exercises.
#[derive(Default)]
struct Coverage {
    events: HashSet<(Event, bool)>,
    truncated: bool,
    /// Exceptions that lost the trace, and that kept it.
    thrown: (bool, bool),
}

#[test]
fn every_golden_file_decodes() {
    let files = golden_files();
    assert!(files.len() >= 8, "expected the golden files, found {files:?}");
    let mut cover = std::collections::HashMap::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        let name = f.display().to_string();
        assert_eq!(text.lines().count(), 1, "{name}: one line");
        let doc: TraceDoc = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        let back = serde_json::to_value(&doc).unwrap();
        let orig: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(back, orig, "{name}: re-encoding changes the document");
        let mut c = Coverage::default();
        for (i, e) in doc.examples.iter().enumerate() {
            example_ok(e, &format!("{name} example {i}"));
            c.events.extend(e.attempts.iter().map(|a| (a.ev, a.token)));
            c.truncated |= e.truncated;
            if e.status == Status::Exception {
                if e.attempts.is_empty() { c.thrown.0 = true } else { c.thrown.1 = true }
            }
        }
        cover.insert(f.file_stem().unwrap().to_string_lossy().into_owned(), c);
    }
    // The grammars written for the goldens exercise what they were written
    // for, so a change to one cannot quietly drop it.
    let choice = &cover["choice"].events;
    for ev in [Event::Enter, Event::Ok, Event::FailEmpty, Event::FailConsumed, Event::Rewind, Event::Commit] {
        assert!(choice.contains(&(ev, false)), "choice.json has no label {ev:?} event");
    }
    for ev in [Event::Ok, Event::FailEmpty, Event::FailConsumed] {
        assert!(choice.contains(&(ev, true)), "choice.json has no token {ev:?} event");
    }
    assert!(cover["capped"].truncated, "capped.json is not truncated");
    assert_eq!(
        cover["throws"].thrown,
        (true, true),
        "throws.json lacks an exception that lost or kept its trace"
    );
    let unicode = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../parsec-traced/golden/unicode.json"),
    )
    .unwrap();
    assert!(unicode.contains('\u{FFFD}'), "unicode.json lost its surrogate label");
}

#[test]
fn unknown_fields_are_refused() {
    let doc = r#"{"version":1,"phase":"run","examples":[],"extra":0}"#;
    assert!(serde_json::from_str::<TraceDoc>(doc).is_err());
    let ex = r#"{"version":1,"phase":"run","examples":[{"input":"","status":"ok","value":"()","consumed":0,"spans":[],"attempts":[{"ev":"enter","label":"x","at":0,"depth":0,"cost":1}],"error":null,"truncated":false}]}"#;
    assert!(serde_json::from_str::<TraceDoc>(ex).is_err());
}

#[test]
fn other_versions_and_missing_keys_are_refused() {
    let ok = r#"{"version":1,"phase":"run","examples":[{"input":"","status":"ok","value":"()","consumed":0,"spans":[],"attempts":[],"error":null,"truncated":false}]}"#;
    assert!(serde_json::from_str::<TraceDoc>(ok).is_ok());
    let v7 = ok.replace(r#""version":1"#, r#""version":7"#);
    let e = serde_json::from_str::<TraceDoc>(&v7).unwrap_err().to_string();
    assert!(e.contains("version 7"), "{e}");
    for key in [r#""value":"()","#, r#""error":null,"#] {
        let missing = ok.replace(key, "");
        assert!(serde_json::from_str::<TraceDoc>(&missing).is_err(), "accepted without {key}");
    }
}

/// A parser can move its position anywhere with `setPosition`, so parsec's
/// line and column are any `Int`. This is what the web build printed for
/// `setPosition (setSourceLine (setSourceColumn p (-5)) (-3)) >> char 'x'`
/// on `y`.
#[test]
fn a_negative_line_and_column_decode() {
    let doc = r#"{"version":1,"phase":"run","examples":[{"input":"y","status":"fail","value":null,"consumed":0,"spans":[],"attempts":[{"ev":"enter","label":"\"x\"","at":0,"depth":0},{"ev":"fail-empty","label":"\"x\"","at":0,"end":0,"depth":0}],"error":{"offset":0,"line":-3,"column":-5,"unexpected":["\"y\""],"expected":["\"x\""],"messages":[],"rendered":"(line -3, column -5):\nunexpected \"y\"\nexpecting \"x\""},"truncated":false}]}"#;
    let d: TraceDoc = serde_json::from_str(doc).unwrap();
    let e = d.examples[0].error.as_ref().unwrap();
    assert_eq!((e.line, e.column), (-3, -5));
    let back = serde_json::to_value(&d).unwrap();
    assert_eq!(back, serde_json::from_str::<serde_json::Value>(doc).unwrap());
}
