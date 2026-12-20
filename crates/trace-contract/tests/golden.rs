//! Every golden file in `parsec-traced/golden/` (written by `ci/golden.sh`
//! under GHC) decodes with the contract's types, re-encodes to the same
//! JSON value, and keeps the rules the types can't state.

use std::path::{Path, PathBuf};

use trace_contract::{Event, Example, Span, Status, TraceDoc};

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

fn spans_ok(spans: &[Span], lo: u64, hi: u64, at: &str) {
    let mut prev = lo;
    for s in spans {
        assert!(
            prev <= s.start && s.start <= s.end && s.end <= hi,
            "{at}: span {s:?} outside [{prev}, {hi}]"
        );
        spans_ok(&s.children, s.start, s.end, at);
        prev = s.end;
    }
}

fn example_ok(e: &Example, at: &str) {
    match e.status {
        Status::Ok => assert!(e.value.is_some() && e.error.is_none(), "{at}: ok needs a value and no error"),
        Status::Fail => {
            assert!(e.value.is_none() && e.error.is_some(), "{at}: fail needs an error and no value")
        }
    }
    let len = e.input.chars().count() as u64;
    assert!(e.consumed <= len, "{at}: consumed {} > length {len}", e.consumed);
    if let Some(err) = &e.error {
        assert!(err.offset <= len, "{at}: error offset past the input");
    }
    spans_ok(&e.spans, 0, if e.status == Status::Ok { e.consumed } else { len }, at);
    for a in &e.attempts {
        assert_eq!(a.end.is_some(), a.ev.has_end(), "{at}: {a:?}");
        if let Some(end) = a.end {
            assert!(a.at <= end && end <= len, "{at}: {a:?}");
        }
    }
}

#[test]
fn every_golden_file_decodes() {
    let files = golden_files();
    assert!(files.len() >= 7, "expected the golden files, found {files:?}");
    let mut events = std::collections::HashSet::new();
    let mut tokens = false;
    let mut truncated = false;
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        let name = f.display().to_string();
        assert_eq!(text.lines().count(), 1, "{name}: one line");
        let doc: TraceDoc = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(doc.version, 1, "{name}");
        let back = serde_json::to_value(&doc).unwrap();
        let orig: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(back, orig, "{name}: re-encoding changes the document");
        for (i, e) in doc.examples.iter().enumerate() {
            example_ok(e, &format!("{name} example {i}"));
            events.extend(e.attempts.iter().map(|a| a.ev));
            tokens |= e.attempts.iter().any(|a| a.token);
            truncated |= e.truncated;
        }
    }
    // The corpus exercises every part of the contract.
    for ev in [Event::Enter, Event::Ok, Event::FailEmpty, Event::FailConsumed, Event::Rewind, Event::Commit] {
        assert!(events.contains(&ev), "no golden file has a {ev:?} event");
    }
    assert!(tokens && truncated, "the goldens need token events and a truncated trace");
}

#[test]
fn unknown_fields_are_refused() {
    let doc = r#"{"version":1,"phase":"run","examples":[],"extra":0}"#;
    assert!(serde_json::from_str::<TraceDoc>(doc).is_err());
    let ex = r#"{"version":1,"phase":"run","examples":[{"input":"","status":"ok","value":"()","consumed":0,"spans":[],"attempts":[{"ev":"enter","label":"x","at":0,"depth":0,"cost":1}],"error":null,"truncated":false}]}"#;
    assert!(serde_json::from_str::<TraceDoc>(ex).is_err());
}
