//! Pure helpers for the shell's panels (`layout.rs`, `panels/source.rs`,
//! `panels/tests.rs`), kept apart so they are tested natively. Owned by
//! agent B.

use trace_contract::Span;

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

/// Labels that only mark layout, drawn as no span (their children still are).
pub const QUIET_LABELS: [&str; 2] = ["white space", "space"];

/// A span to draw: where it sits in the tree and its colour depth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flat {
    /// Child indexes from the top-level list.
    pub path: Vec<usize>,
    /// The label.
    pub name: String,
    /// Start, in code points.
    pub start: u64,
    /// End, in code points.
    pub end: u64,
    /// Nesting among the drawn spans, from 1.
    pub depth: usize,
}

/// The spans to draw, outermost first: quiet labels and empty spans are
/// left out, and don't count for the depth of what is inside them.
#[must_use]
pub fn flatten(spans: &[Span]) -> Vec<Flat> {
    fn walk(spans: &[Span], path: &mut Vec<usize>, depth: usize, out: &mut Vec<Flat>) {
        for (i, s) in spans.iter().enumerate() {
            path.push(i);
            let shown = s.start < s.end && !QUIET_LABELS.contains(&s.name.as_str());
            if shown {
                out.push(Flat {
                    path: path.clone(),
                    name: s.name.clone(),
                    start: s.start,
                    end: s.end,
                    depth: depth + 1,
                });
            }
            walk(&s.children, path, depth + usize::from(shown), out);
            path.pop();
        }
    }
    let mut out = Vec::new();
    walk(spans, &mut Vec::new(), 0, &mut out);
    out
}

/// The `data-depth` colour for a nesting depth: 1 to 8, then round again.
#[must_use]
pub fn depth_attr(depth: usize) -> usize {
    (depth.max(1) - 1) % 8 + 1
}

/// A path as a `data-span` value: `0.2.1`.
#[must_use]
pub fn path_key(path: &[usize]) -> String {
    path.iter().map(ToString::to_string).collect::<Vec<_>>().join(".")
}

/// The path in a `data-span` value; `None` for an empty or bad one.
#[must_use]
pub fn parse_path(key: &str) -> Option<Vec<usize>> {
    if key.is_empty() {
        return None;
    }
    key.split('.').map(|p| p.parse().ok()).collect()
}

/// The span at `path`, with the spans above it, outermost first.
#[must_use]
pub fn lineage<'a>(spans: &'a [Span], path: &[usize]) -> Option<Vec<(Vec<usize>, &'a Span)>> {
    let mut out = Vec::new();
    let mut level = spans;
    for (n, &i) in path.iter().enumerate() {
        let s = level.get(i)?;
        out.push((path[..=n].to_vec(), s));
        level = &s.children;
    }
    Some(out)
}

/// The text the editor must take, if it differs from what it shows: the
/// selected example's text (`None` when nothing is selected).
#[must_use]
pub fn sync_text(shown: &str, example: Option<&str>) -> Option<String> {
    example.filter(|e| *e != shown).map(str::to_string)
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

    fn span(name: &str, start: u64, end: u64, children: Vec<Span>) -> Span {
        Span { name: name.into(), start, end, children }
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
    fn flatten_skips_quiet_and_empty_spans() {
        let spans = vec![span(
            "value",
            0,
            9,
            vec![
                span("white space", 0, 1, vec![]),
                span("space", 1, 9, vec![span("number", 2, 4, vec![])]),
                span("eof", 9, 9, vec![]),
            ],
        )];
        let flat = flatten(&spans);
        let got: Vec<_> = flat.iter().map(|f| (path_key(&f.path), f.name.as_str(), f.depth)).collect();
        assert_eq!(got, vec![("0".into(), "value", 1), ("0.1.0".into(), "number", 2)]);
        assert_eq!(depth_attr(1), 1);
        assert_eq!(depth_attr(9), 1);
        assert_eq!(depth_attr(10), 2);
    }

    #[test]
    fn paths_round_trip_and_lead_to_spans() {
        assert_eq!(parse_path("0.12.3"), Some(vec![0, 12, 3]));
        assert_eq!(parse_path(""), None);
        assert_eq!(parse_path("0.x"), None);
        let spans = vec![span("a", 0, 5, vec![span("b", 1, 2, vec![]), span("c", 2, 5, vec![])])];
        let names: Vec<_> = lineage(&spans, &[0, 1]).unwrap().iter().map(|(_, s)| s.name.clone()).collect();
        assert_eq!(names, vec!["a", "c"]);
        assert!(lineage(&spans, &[0, 2]).is_none());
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
}
