//! Pure helpers for the shell's panels (`layout.rs`, `panels/source.rs`,
//! `panels/tests.rs`), kept apart so they are tested natively. Owned by
//! agent B.

use crate::derive::SpanId;
use std::sync::Arc;
use trace_contract::{Example, Span, SpanIndex, TraceDoc};

/// `UserParser.hs:12:5` (or `UserParser.hs:12:`) in a runtime message.
pub fn location_in(message: &str) -> Option<(u32, Option<u32>)> {
    const FILE: &str = "UserParser.hs:";
    let rest = &message[message.find(FILE)? + FILE.len()..];
    let digits = |s: &str| s.chars().take_while(char::is_ascii_digit).collect::<String>();
    let line_digits = digits(rest);
    let line: u32 = line_digits.parse().ok()?;
    let column = rest[line_digits.len()..].strip_prefix(':').and_then(|s| digits(s).parse().ok());
    Some((line, column))
}

/// The `parser :: T` line's type, if the module has one.
pub fn parser_type(source: &str) -> Option<String> {
    source.lines().find_map(|l| {
        let rest = l.strip_prefix("parser")?.trim_start().strip_prefix("::")?;
        Some(rest.trim().to_string()).filter(|t| !t.is_empty())
    })
}

/// A span's `data-span` value: its index in the example's `spans`.
#[must_use]
pub fn span_key(id: SpanId) -> String {
    id.to_string()
}

/// The span index in a `data-span` value; `None` for a bad one.
#[must_use]
pub fn parse_span(key: &str) -> Option<SpanId> {
    key.parse().ok()
}

/// The span `id`, with the spans above it, outermost first; `None` if
/// there is no such span.
#[must_use]
pub fn lineage(spans: &[Span], id: SpanId) -> Option<Vec<(SpanId, &Span)>> {
    let ids = SpanIndex::new(spans).lineage(id);
    (!ids.is_empty()).then(|| ids.into_iter().map(|i| (i, &spans[i])).collect())
}

/// The scheduler's key for the test strings: the tabs, in order, and the
/// options, which count as part of them (changing one reruns without a
/// compile). The tab ids are in the key as well as the texts, because
/// results are matched to tabs by id ([`entry_for`]): tabs that come back
/// with the same texts and new ids, as when the gallery reloads the
/// grammar on screen, need a run, or no tab finds its result.
pub fn examples_key<'a, O: std::hash::Hash>(
    tabs: impl IntoIterator<Item = (u32, &'a str)>,
    options: O,
) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    for (id, text) in tabs {
        id.hash(&mut h);
        text.hash(&mut h);
    }
    options.hash(&mut h);
    h.finish()
}

/// The trace's entry for tab `id`, in a trace run on the tabs `ids` (in
/// order). A tab removed or added since has none. An entry for other text
/// than the tab's counts only while a run is pending (`stale`), when the
/// panels show it dimmed as the last run's.
pub fn entry_for<'a>(
    examples: &'a [Example],
    ids: &[u32],
    id: u32,
    text: &str,
    stale: bool,
) -> Option<&'a Example> {
    examples.get(entry_index(examples, ids, id, text, stale)?)
}

/// Where [`entry_for`]'s entry is in `examples`.
pub fn entry_index(examples: &[Example], ids: &[u32], id: u32, text: &str, stale: bool) -> Option<usize> {
    let at = ids.iter().position(|&x| x == id)?;
    examples.get(at).is_some_and(|e| stale || e.input == text).then_some(at)
}

/// A trace's entry for a tab, holding the trace: it reads as the
/// [`Example`], clones as a pointer, and two are equal when they are the
/// same entry of the same trace. A memo holding one never walks or copies
/// the example (its attempts can be thousands of events) to see whether it
/// changed.
#[derive(Clone, Debug)]
pub struct Entry {
    doc: Arc<TraceDoc>,
    at: usize,
}

impl Entry {
    /// The entry for tab `id` ([`entry_for`]).
    pub fn find(doc: &Arc<TraceDoc>, ids: &[u32], id: u32, text: &str, stale: bool) -> Option<Self> {
        let at = entry_index(&doc.examples, ids, id, text, stale)?;
        Some(Self { doc: Arc::clone(doc), at })
    }

    /// Whether this is entry `at` of `doc`.
    pub fn is(&self, doc: &Arc<TraceDoc>, at: usize) -> bool {
        Arc::ptr_eq(&self.doc, doc) && self.at == at
    }
}

impl std::ops::Deref for Entry {
    type Target = Example;
    fn deref(&self) -> &Example {
        &self.doc.examples[self.at]
    }
}

impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        other.is(&self.doc, self.at)
    }
}

impl Eq for Entry {}

/// Hands out the test tabs' ids. Results are paired with tabs by id
/// ([`entry_for`]), so no id is handed out twice in a page session, even
/// after its tab is removed or the tabs are replaced.
#[derive(Debug, Default)]
pub struct TabIds {
    next: u32,
}

impl TabIds {
    /// A new id, above every id handed out before and every id in `tabs`.
    pub fn take(&mut self, tabs: &[u32]) -> u32 {
        let id = tabs.iter().map(|&t| t + 1).fold(self.next, u32::max);
        self.next = id + 1;
        id
    }
}

/// The text the editor must take, if it differs from what it shows: the
/// selected example's text (`None` when nothing is selected).
#[must_use]
pub fn sync_text(shown: &str, example: Option<&str>) -> Option<String> {
    example.filter(|e| *e != shown).map(str::to_string)
}

/// A worker that fails to load after one loaded: the site's hashed runtime
/// files were most likely replaced by a deploy, and only a reload fetches
/// the new ones.
pub const UPDATED: &str = "the site was probably updated since this page was opened";

/// A worker that fails to load before any has: the page may be a copy from
/// the browser's cache that names runtime files a deploy has since deleted.
pub const MAYBE_UPDATED: &str = "the site may have been updated since this copy of the page was saved";

/// A runtime failure's message, with a hint to reload when the site was
/// likely updated under the page. `broken`: the runtime can't start (else a
/// worker crashed). `load`: the failure was the runtime's files not loading,
/// or a worker of another protocol. `loaded`: a worker loaded on this page.
#[must_use]
pub fn with_update_hint(message: &str, broken: bool, load: bool, loaded: bool) -> String {
    match (broken, load, loaded) {
        (true, _, true) => format!("{UPDATED} ({message})"),
        (true, true, false) => format!("{MAYBE_UPDATED} ({message})"),
        (false, true, true) => format!("{message}; {UPDATED}, reload the page"),
        _ => message.to_owned(),
    }
}

/// The start of `text` for a tab: `n` code points, line breaks as `⏎`,
/// `…` when cut.
#[must_use]
pub fn snippet(text: &str, n: usize) -> String {
    let mut out: String = text.chars().take(n).map(|c| if c == '\n' { '\u{23ce}' } else { c }).collect();
    if text.chars().nth(n).is_some() {
        out.push('\u{2026}');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ex(input: &str) -> Example {
        serde_json::from_value(serde_json::json!({
            "input": input, "status": "ok", "value": "()", "consumed": 0, "spans": [], "attempts": [],
            "error": null, "truncated": false
        }))
        .unwrap()
    }

    #[test]
    fn tabs_with_new_ids_get_a_new_key() {
        // The gallery reloads the grammar on screen: same texts and options,
        // new tab ids. The last run's results are under the old ids, so the
        // key must change, or nothing reruns and every tab says "not run yet".
        let before = examples_key([(0, "a"), (1, "b")], (200, 5000, false));
        assert_ne!(before, examples_key([(2, "a"), (3, "b")], (200, 5000, false)));
        assert_eq!(before, examples_key([(0, "a"), (1, "b")], (200, 5000, false)));
        assert_ne!(before, examples_key([(0, "a"), (1, "c")], (200, 5000, false)));
        assert_ne!(before, examples_key([(0, "a"), (1, "b")], (200, 5000, true)));
        // A run's ids and its entries still pair up under the new key's tabs.
        let trace = [ex("a"), ex("b")];
        assert!(entry_for(&trace, &[0, 1], 2, "a", false).is_none());
        assert!(entry_for(&trace, &[2, 3], 2, "a", false).is_some());
    }

    #[test]
    fn a_tab_gets_its_own_entry_after_another_is_removed() {
        // Run on tabs 0, 1, 2; tab 1 was removed while the run was in flight.
        let trace = [ex("a"), ex("b"), ex("c")];
        let ids = [0, 1, 2];
        assert_eq!(entry_for(&trace, &ids, 2, "c", true).map(|e| e.input.as_str()), Some("c"));
        assert_eq!(entry_for(&trace, &ids, 0, "a", true).map(|e| e.input.as_str()), Some("a"));
        // A tab added since has none, even if its position had one.
        assert_eq!(entry_for(&trace, &ids, 3, "b", true), None);
        // Edited: dimmed while stale, gone once the trace is current.
        assert_eq!(entry_for(&trace, &ids, 2, "cc", true).map(|e| e.input.as_str()), Some("c"));
        assert_eq!(entry_for(&trace, &ids, 2, "cc", false), None);
        // A trace with fewer entries than tabs (it cannot happen, but no panic).
        assert_eq!(entry_for(&trace[..1], &ids, 2, "c", true), None);
    }

    fn doc(inputs: &[&str]) -> Arc<TraceDoc> {
        let examples: Vec<serde_json::Value> =
            inputs.iter().map(|i| serde_json::to_value(ex(i)).unwrap()).collect();
        Arc::new(
            serde_json::from_value(serde_json::json!({"version": 1, "phase": "run", "examples": examples}))
                .unwrap(),
        )
    }

    #[test]
    fn an_entry_is_the_one_entry_for_finds() {
        let d = doc(&["a", "b", "c"]);
        let ids = [0, 1, 2];
        for (id, text, stale) in
            [(2, "c", false), (0, "a", true), (3, "b", true), (2, "cc", true), (2, "cc", false)]
        {
            let want = entry_for(&d.examples, &ids, id, text, stale);
            let got = Entry::find(&d, &ids, id, text, stale);
            assert_eq!(got.as_deref(), want, "{id} {text} {stale}");
            assert_eq!(entry_index(&d.examples, &ids, id, text, stale), got.as_ref().map(|e| e.at));
        }
    }

    #[test]
    fn entries_compare_by_trace_and_place_not_by_content() {
        let d = doc(&["a", "a"]);
        let ids = [0, 1];
        let first = Entry::find(&d, &ids, 0, "a", false).unwrap();
        assert_eq!(first, first.clone());
        assert_eq!(first, Entry::find(&d, &ids, 0, "a", false).unwrap());
        // The same example in another place, or in another trace (a new
        // run that printed the same), is another entry: the panels derive
        // from the trace, so a new trace is always news to them.
        assert_ne!(first, Entry::find(&d, &ids, 1, "a", false).unwrap());
        let again = doc(&["a", "a"]);
        assert_eq!(*again, *d);
        assert_ne!(first, Entry::find(&again, &ids, 0, "a", false).unwrap());
        assert!(first.is(&d, 0) && !first.is(&again, 0));
    }

    #[test]
    fn a_removed_tab_id_is_never_handed_out_again() {
        let mut ids = TabIds::default();
        let mut tabs: Vec<u32> = Vec::new();
        for _ in 0..3 {
            let id = ids.take(&tabs);
            tabs.push(id);
        }
        assert_eq!(tabs, [0, 1, 2]);
        let mut seen = tabs.clone();
        // Remove the last tab, then add one: it must not take the removed
        // tab's id, or it would show that tab's dimmed results as its own.
        tabs.pop();
        let added = ids.take(&tabs);
        assert!(!seen.contains(&added), "the new tab took id {added}, used before");
        tabs.push(added);
        seen.push(added);
        // A gallery load replaces the tabs: none of the new ones reuses an id.
        let loaded: Vec<u32> = (0..3).map(|_| ids.take(&tabs)).collect();
        assert!(
            loaded.iter().all(|id| !seen.contains(id)),
            "the gallery reused ids: {loaded:?}, used {seen:?}"
        );
        let mut unique = loaded.clone();
        unique.dedup();
        assert_eq!(unique, loaded);
    }

    #[test]
    fn tab_ids_start_above_ids_from_elsewhere() {
        let mut ids = TabIds::default();
        assert_eq!(ids.take(&[4, 7]), 8);
        assert_eq!(ids.take(&[]), 9);
    }

    fn span(name: &str, start: u64, end: u64, depth: u32) -> Span {
        Span { name: name.into(), start, end, depth }
    }

    #[test]
    fn finds_the_location_in_a_runtime_message() {
        assert_eq!(location_in("UserParser.hs:12:5: Prelude.head: empty list"), Some((12, Some(5))));
        assert_eq!(location_in("error, called at UserParser.hs:7:3 in main"), Some((7, Some(3))));
        assert_eq!(location_in("UserParser.hs:9: oops"), Some((9, None)));
        assert_eq!(location_in("Prelude.head: empty list"), None);
    }

    #[test]
    fn reads_the_parser_type() {
        assert_eq!(parser_type("module M where\nparser :: P JSON\nparser = x"), Some("P JSON".into()));
        assert_eq!(parser_type("parserX :: Int"), None);
        assert_eq!(parser_type("p = 1"), None);
    }

    #[test]
    fn keys_round_trip_and_lead_to_spans() {
        assert_eq!(parse_span(&span_key(12)), Some(12));
        assert_eq!(parse_span(""), None);
        assert_eq!(parse_span("0.1"), None);
        // a [b, c]
        let spans = vec![span("a", 0, 5, 0), span("b", 1, 2, 1), span("c", 2, 5, 1)];
        let names: Vec<_> = lineage(&spans, 2).unwrap().iter().map(|(_, s)| s.name.clone()).collect();
        assert_eq!(names, vec!["a", "c"]);
        assert_eq!(lineage(&spans, 2).unwrap().iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![0, 2]);
        assert!(lineage(&spans, 3).is_none());
    }

    #[test]
    fn the_editor_takes_a_replaced_example() {
        // The gallery replaced the list and example 0 is selected again: the
        // editor must take the new text even though the index didn't change.
        assert_eq!(sync_text("old", Some("new")), Some("new".into()));
        assert_eq!(sync_text("same", Some("same")), None);
        assert_eq!(sync_text("kept", None), None);
    }

    #[test]
    fn snippets_count_code_points() {
        assert_eq!(snippet("ab\ncd", 10), "ab\u{23ce}cd");
        assert_eq!(snippet("😀😀😀", 2), "😀😀\u{2026}");
    }

    #[test]
    fn a_runtime_that_never_loaded_hints_at_a_cached_page() {
        // A cached index.html names hashed runtime files a deploy deleted:
        // the first boot fails to load, before any worker has.
        let m = with_update_hint("worker error: the worker script did not load", true, true, false);
        assert!(m.starts_with(MAYBE_UPDATED), "{m}");
        assert!(m.ends_with("(worker error: the worker script did not load)"), "{m}");
        // A boot that only timed out says nothing of a deploy.
        assert_eq!(with_update_hint("no ready within 30 s", true, false, false), "no ready within 30 s");
    }

    #[test]
    fn a_runtime_that_loaded_before_hints_at_an_update() {
        assert_eq!(with_update_hint("m", true, false, true), format!("{UPDATED} (m)"));
        assert_eq!(with_update_hint("m", false, true, true), format!("m; {UPDATED}, reload the page"));
        // A crash of a worker that loaded is not a deploy's doing.
        assert_eq!(with_update_hint("m", false, false, true), "m");
        assert_eq!(with_update_hint("m", false, false, false), "m");
    }
}
