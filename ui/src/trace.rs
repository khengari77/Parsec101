//! The trace, decoded once. A run's JSON (from the worker or a fixture)
//! becomes one `Arc<TraceDoc>` that `last_trace`, `run` and every panel
//! share: a trace of megabytes is never cloned, and two signals holding the
//! same trace compare by pointer (`Arc<T: Eq>` does) instead of walking it.

use std::sync::Arc;
use trace_contract::TraceDoc;

/// Decodes a trace document.
///
/// # Errors
/// What serde says, for JSON that isn't a trace of this contract's version.
pub fn decode(json: &str) -> Result<Arc<TraceDoc>, serde_json::Error> {
    serde_json::from_str(json).map(Arc::new)
}

/// Why [`decode_run`] refused a run's document.
#[derive(Debug)]
pub enum Refused {
    /// It isn't a trace of this contract's version ([`decode`]).
    Decode(serde_json::Error),
    /// Its rows aren't the test strings the run was sent.
    Rows,
}

/// The runtime error for [`Refused::Rows`], as the worker said it when the
/// check was its own.
pub const ROWS_REFUSED: &str = "the harness printed rows that are not the test strings";

/// Decodes the document of a run that was sent the test strings `sent`, and
/// refuses one that hasn't exactly one row per string, in order, each with
/// that string as its `input`.
///
/// The harness prints the examples one at a time, inside the run's
/// markers, and the user's code runs in between. A parser that got IO past
/// the guard can't print the markers (it never learns the nonce), but it
/// could print rows of its own into that line: an added or a replaced row
/// is refused here, and a real row folded into a field of another is a
/// type or a duplicate field, which [`decode`] refuses. The worker checks
/// only the version (`runtime/worker/engine-v1.js`): parsing a trace of
/// megabytes there too cost as much as this decode.
///
/// The strings compared are the ones sent. The worker writes each to `ex/`
/// as it is, but for a lone surrogate, which becomes U+FFFD, and a Rust
/// `String` can't hold one (one typed into the page is U+FFFD by the time
/// it gets here); CR and CRLF are `\n` before a string reaches the state.
///
/// # Errors
/// [`Refused::Decode`] as [`decode`] says, then [`Refused::Rows`].
pub fn decode_run(json: &str, sent: &[String]) -> Result<Arc<TraceDoc>, Refused> {
    let doc = decode(json).map_err(Refused::Decode)?;
    let rows = &doc.examples;
    if rows.len() == sent.len() && rows.iter().zip(sent).all(|(e, s)| e.input == *s) {
        Ok(doc)
    } else {
        Err(Refused::Rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn golden(name: &str) -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../parsec-traced/golden")
            .join(format!("{name}.json"));
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn a_golden_trace_decodes() {
        let json = golden("expr");
        let doc = decode(&json).unwrap();
        assert_eq!(*doc, serde_json::from_str::<TraceDoc>(&json).unwrap());
    }

    #[test]
    fn another_version_is_refused() {
        let json = golden("expr").replacen("\"version\":1", "\"version\":2", 1);
        assert!(decode(&json).unwrap_err().to_string().contains("trace version 2"));
    }

    /// A document whose rows have these inputs, each row a real one of the
    /// `throws` golden; every '@' escaped as `\u0040`, as the harness does.
    fn doc_of(inputs: &[&str]) -> String {
        let golden: serde_json::Value = serde_json::from_str(&golden("throws")).unwrap();
        let row = &golden["examples"][0];
        let rows: Vec<_> = inputs
            .iter()
            .map(|i| {
                let mut r = row.clone();
                r["input"] = (*i).into();
                r
            })
            .collect();
        let doc = serde_json::json!({"version": 1, "phase": "run", "examples": rows});
        serde_json::to_string(&doc).unwrap().replace('@', "\\u0040")
    }

    fn sent(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| (*s).to_owned()).collect()
    }

    fn rows_refused(json: &str, to: &[&str]) -> bool {
        matches!(decode_run(json, &sent(to)), Err(Refused::Rows))
    }

    #[test]
    fn a_run_whose_rows_are_its_test_strings_decodes() {
        let json = golden("throws");
        let doc = decode_run(&json, &sent(&["a", "!", "?", "b"])).unwrap();
        assert_eq!(*doc, *decode(&json).unwrap());
        assert!(decode_run(&doc_of(&[]), &[]).is_ok(), "no test strings, no rows");
    }

    #[test]
    fn rows_that_are_not_the_test_strings_are_refused() {
        // What a parser that got IO past the guard could print into the
        // harness's line between two examples, inside the genuine markers.
        assert!(rows_refused(&doc_of(&["forged", "12", "x"]), &["12", "x"]), "a row added before");
        assert!(rows_refused(&doc_of(&["12", "x", "forged"]), &["12", "x"]), "a row added after");
        assert!(rows_refused(&doc_of(&["forged", "x"]), &["12", "x"]), "an input changed");
        assert!(rows_refused(&doc_of(&["12"]), &["12", "x"]), "a row missing");
        assert!(rows_refused(&doc_of(&[]), &["12"]), "no rows at all");
        assert!(rows_refused(&doc_of(&["x", "12"]), &["12", "x"]), "rows out of order");
        assert!(rows_refused(&doc_of(&["a"]), &[]), "a row with no test string");
        assert!(rows_refused(&doc_of(&["12 "]), &["12"]), "a space added");
        // A row folded into a field of another fails the decode itself.
        let folded =
            golden("throws").replacen(r#""truncated":false}"#, r#""truncated":false,"input":"b"}"#, 1);
        assert!(matches!(decode_run(&folded, &sent(&["a", "!", "?", "b"])), Err(Refused::Decode(_))));
        assert_eq!(ROWS_REFUSED, "the harness printed rows that are not the test strings");
    }

    #[test]
    fn odd_test_strings_match_their_rows() {
        // Empty, spaces, unicode (astral, U+200B, a BOM, NBSP, U+2028), a
        // lone surrogate as it arrives (U+FFFD), '@' and the other
        // characters the harness escapes, a fake END marker, a long one.
        let long = "ab".repeat(2500);
        let odd = [
            "",
            " ",
            "  12  ",
            "\u{e4}\u{20ac}\u{1F600}\u{200b}",
            "\u{FEFF}x",
            "\u{a0}\u{2028}",
            "a\u{FFFD}b",
            "@\"\\\t\n\u{1}\u{0}\u{7f}",
            "@@END0123456789abcdef@@",
            &long,
        ];
        let json = doc_of(&odd);
        assert!(json.contains(r"\u0040"), "the '@' are escaped as the harness does");
        assert!(decode_run(&json, &sent(&odd)).is_ok());
        // The harness's own escapes for '@', controls and U+FFFD.
        let escaped = doc_of(&["x"]).replacen(r#""input":"x""#, r#""input":"\u0040\u0001\t\ufffd""#, 1);
        assert!(decode_run(&escaped, &sent(&["@\u{1}\t\u{FFFD}"])).is_ok());
    }
}
