//! The flat spans and their index: no input, however deep or malformed,
//! makes reading a trace or walking its spans recurse or panic.

use trace_contract::{Span, SpanIndex, TraceDoc};

fn span(depth: u32) -> Span {
    Span { name: "x".into(), start: 0, end: 0, depth }
}

/// The tree the slow, obvious way: the parent is the nearest earlier span
/// with a smaller depth.
fn parents_by_definition(spans: &[Span]) -> Vec<Option<usize>> {
    (0..spans.len()).map(|i| (0..i).rev().find(|&j| spans[j].depth < spans[i].depth)).collect()
}

/// A small deterministic generator (xorshift), so the test needs no crate.
struct Rng(u64);
impl Rng {
    fn next(&mut self, below: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % u64::from(below)) as u32
    }
}

#[test]
fn the_index_is_the_tree_for_any_depths() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for case in 0..2000 {
        let n = rng.next(24) as usize;
        // Well-formed lists and wild ones (depths that jump) alike.
        let wild = case % 3 == 0;
        let mut spans = Vec::new();
        let mut prev = 0;
        for i in 0..n {
            let d = if wild {
                rng.next(6)
            } else if i == 0 {
                0
            } else {
                rng.next(prev + 2)
            };
            prev = d;
            spans.push(span(d));
        }
        let index = SpanIndex::new(&spans);
        let parents = parents_by_definition(&spans);
        assert_eq!(index.len(), n);
        let mut child_of: Vec<Option<usize>> = vec![None; n];
        let mut seen = vec![false; n];
        for r in index.roots() {
            assert!(!seen[r]);
            seen[r] = true;
        }
        for i in 0..n {
            assert_eq!(index.parent(i), parents[i], "case {case}: parent of {i} in {spans:?}");
            assert!(index.end(i) > i && index.end(i) <= n);
            let mut last = i;
            for c in index.children(i) {
                assert!(c > last && c < index.end(i), "case {case}: child {c} of {i}");
                assert!(!seen[c], "case {case}: span {c} reached twice");
                seen[c] = true;
                child_of[c] = Some(i);
                last = c;
            }
            let line = index.lineage(i);
            assert_eq!(line.last(), Some(&i));
            assert!(line.windows(2).all(|w| parents[w[1]] == Some(w[0])));
            assert_eq!(parents[line[0]], None);
        }
        assert!(seen.iter().all(|&s| s), "case {case}: a span is in no sibling list: {spans:?}");
        assert_eq!(child_of, parents, "case {case}");
        let depths = index.depths();
        if !wild {
            assert!(spans.iter().zip(&depths).all(|(s, &d)| s.depth as usize == d), "case {case}");
        }
        assert!(index.lineage(n).is_empty());
        assert_eq!(index.children(n).count(), 0);
        assert_eq!(index.end(n + 7), n);
    }
}

/// One example whose spans nest `depth` deep: the JSON a grammar like
/// `value = brackets value <?> "array"` gives on `[[[...]]]`.
fn nested_doc(depth: u32) -> String {
    let spans: Vec<String> = (0..depth)
        .map(|d| format!(r#"{{"name":"array","start":{d},"end":{},"depth":{d}}}"#, 2 * depth - d))
        .collect();
    format!(
        r#"{{"version":1,"phase":"run","examples":[{{"input":"","status":"ok","value":"()","consumed":0,"spans":[{}],"attempts":[],"error":null,"truncated":false}}]}}"#,
        spans.join(",")
    )
}

#[test]
fn a_hundred_thousand_nested_spans_decode_copy_compare_and_drop() {
    // On a thread with a small stack: 64 KiB, far less than a browser gives
    // wasm (1 MiB). Nested span objects needed a frame or two per level in
    // each of serde, Clone, PartialEq and Drop, and serde_json refused them
    // at 128 levels.
    let run = std::thread::Builder::new().stack_size(64 * 1024).spawn(|| {
        let text = nested_doc(100_000);
        let doc: TraceDoc = serde_json::from_str(&text).unwrap();
        let copy = doc.clone();
        assert_eq!(doc, copy);
        let spans = &doc.examples[0].spans;
        let index = SpanIndex::new(spans);
        assert_eq!(index.roots().collect::<Vec<_>>(), vec![0]);
        assert_eq!(index.lineage(99_999).len(), 100_000);
        assert_eq!(index.depths()[99_999], 99_999);
        assert_eq!(index.children(99_998).collect::<Vec<_>>(), vec![99_999]);
        assert_eq!(serde_json::to_string(&doc).unwrap(), text);
        drop(copy);
        drop(doc);
    });
    run.unwrap().join().unwrap();
}

/// No type of the contract may contain itself, directly or through
/// another: a derived `Deserialize`, `Clone`, `PartialEq` or `Drop` of such
/// a type recurses as deep as the data nests, and the data's depth is the
/// user's to choose. This reads the source, because Rust has no way to ask.
#[test]
fn no_contract_type_contains_itself() {
    let src = include_str!("../src/lib.rs");
    // name -> the text of its definition's body
    let mut bodies: Vec<(String, String)> = Vec::new();
    let mut rest = src;
    while let Some(at) =
        ["pub struct ", "pub enum "].iter().filter_map(|k| rest.find(k).map(|i| i + k.len())).min()
    {
        rest = &rest[at..];
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let Some(open) = rest.find(['{', ';']) else { break };
        if rest.as_bytes()[open] == b';' {
            bodies.push((name, String::new()));
            continue;
        }
        let mut level = 0;
        let mut close = open;
        for (i, c) in rest[open..].char_indices() {
            match c {
                '{' => level += 1,
                '}' => level -= 1,
                _ => {}
            }
            if level == 0 {
                close = open + i;
                break;
            }
        }
        // Doc comments may name any type; only the fields count.
        let body: String = rest[open..close]
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        bodies.push((name, body));
        rest = &rest[close..];
    }
    let names: Vec<&str> = bodies.iter().map(|(n, _)| n.as_str()).collect();
    for wanted in ["TraceDoc", "Example", "Span", "Attempt", "ParseError", "SpanIndex"] {
        assert!(names.contains(&wanted), "the scan missed {wanted}: {names:?}");
    }
    let mentions = |body: &str, name: &str| {
        body.match_indices(name).any(|(i, _)| {
            let before = body[..i].chars().next_back();
            let after = body[i + name.len()..].chars().next();
            let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
            !word(before) && !word(after)
        })
    };
    let uses = |n: &str| -> Vec<&str> {
        let body = &bodies.iter().find(|(m, _)| m == n).unwrap().1;
        names.iter().copied().filter(|m| mentions(body, m)).collect()
    };
    for start in &names {
        // Everything reachable from `start`, by a worklist.
        let mut reach: Vec<&str> = uses(start);
        let mut k = 0;
        while k < reach.len() {
            for u in uses(reach[k]) {
                if !reach.contains(&u) {
                    reach.push(u);
                }
            }
            k += 1;
        }
        assert!(!reach.contains(start), "{start} contains itself (through {reach:?})");
    }
}
