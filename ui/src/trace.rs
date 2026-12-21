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
}
