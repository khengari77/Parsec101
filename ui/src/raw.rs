//! The raw-answer panel's copy of the worker's last answer. A run's answer
//! holds its trace as a JSON string, 3.7 MB at a cap of 50,000, that
//! `trace::decode` has already made into the `TraceDoc` every panel shares
//! (which keeps no part of the string): only this panel shows it. So the
//! trace is kept only while the panel is open, and otherwise only its size,
//! with a note in its place that says why it isn't there.

use worker_client::protocol::Outcome;
use worker_client::supervisor::Answer;

/// The last answer, as the raw-answer panel shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raw {
    answer: Answer,
    /// The trace was taken out (its place holds the note).
    dropped: bool,
}

impl Raw {
    /// The answer as it came, with its trace only if the panel is `open`.
    #[must_use]
    pub fn new(answer: Answer, open: bool) -> Self {
        let mut raw = Self { answer, dropped: false };
        if !open {
            raw.drop_trace();
        }
        raw
    }

    /// Lets the trace go, as the panel closes; its size stays, in the note.
    pub fn drop_trace(&mut self) {
        if self.dropped {
            return;
        }
        if let Answer::Done { outcome: Outcome::Run { json }, .. } = &mut self.answer {
            *json = format!(
                "[not kept: {} bytes. This panel keeps a run's trace only while it is open; \
                 press Ctrl+Enter to run again and see it.]",
                json.len()
            );
            self.dropped = true;
        }
    }

    /// The answer as pretty JSON.
    #[must_use]
    pub fn text(&self) -> String {
        serde_json::to_string_pretty(&self.answer).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use worker_client::protocol::CrashKind;

    /// A run's answer whose trace is `bytes` long.
    fn run(bytes: usize) -> Answer {
        let mut timings = serde_json::Map::new();
        timings.insert("total".into(), 12.into());
        Answer::Done { outcome: Outcome::Run { json: "x".repeat(bytes) }, timings }
    }

    fn trace(raw: &Raw) -> &str {
        match &raw.answer {
            Answer::Done { outcome: Outcome::Run { json }, .. } => json,
            _ => "",
        }
    }

    #[test]
    fn a_closed_panel_keeps_only_the_traces_size() {
        let raw = Raw::new(run(1_000_000), false);
        assert!(trace(&raw).len() < 1_000, "{} bytes of trace kept", trace(&raw).len());
        let text = raw.text();
        assert!(text.contains("1000000 bytes") && text.contains("not kept"), "{text}");
        assert!(text.contains("\"total\": 12"), "the rest of the answer shows: {text}");
    }

    #[test]
    fn an_open_panel_keeps_the_trace_until_it_closes() {
        let mut raw = Raw::new(run(10), true);
        assert!(raw.text().contains("\"json\": \"xxxxxxxxxx\""), "{}", raw.text());
        raw.drop_trace();
        assert!(trace(&raw).starts_with('['), "{}", trace(&raw));
        // Closing again keeps the trace's size, not the note's.
        raw.drop_trace();
        assert!(raw.text().contains("10 bytes"), "{}", raw.text());
    }

    #[test]
    fn answers_without_a_trace_are_kept_whole() {
        let answer = Answer::Crashed { kind: CrashKind::Oom, reason: "heap".into() };
        let mut raw = Raw::new(answer.clone(), false);
        raw.drop_trace();
        assert_eq!(raw.text(), serde_json::to_string_pretty(&answer).unwrap());
    }
}
