//! The trace JSON, version 1: what `Text.Parsec.Trace.Run.runExamples`
//! (parsec-traced) prints for one run, between the `@@BEGIN<nonce>@@` and
//! `@@END<nonce>@@` markers, on one line.
//!
//! These types are the contract. Every struct refuses unknown fields, so a
//! field added on the Haskell side fails `cargo test -p trace-contract`
//! (which decodes every file in `parsec-traced/golden/`) until it is added
//! here too.
//!
//! Positions (`at`, `end`, `start`, `offset`, `consumed`) count Unicode code
//! points from the start of the input, not bytes or UTF-16 units. Strings
//! are UTF-8 JSON. The harness escapes `"` and `\`, writes `\n`, `\r` and
//! `\t`, and writes the other characters below U+0020 as `\u00XX`. It writes
//! `@` as `\u0040`, so no string can contain a marker. It replaces a
//! surrogate code point (which a Haskell `String` can hold but UTF-8 cannot)
//! with U+FFFD. Every other character, DEL and C1 controls included, is
//! raw.
//!
//! The rules below hold for parsers that move only forwards through the
//! input. A parser that rewrites the parser state (`setParserState`,
//! `setInput`, `setPosition`) can put positions out of order. Spans may then
//! not nest, and `end` may come before `at`.

use serde::{Deserialize, Serialize};

/// The contract's version: 1, and a document with any other number fails
/// to decode.
///
/// Version 1 has changed shape before the first deploy (`children` became
/// `depth`, `status` gained `exception`) without a bump: it has never been
/// released, nothing outside this repo reads it, and the UI, worker and
/// harness are built and deployed together behind hashed URLs, so a page
/// can't load a harness from another build. The first change to the shape
/// after the first deploy makes it 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct Version1;

impl TryFrom<u32> for Version1 {
    type Error = String;
    fn try_from(v: u32) -> Result<Self, String> {
        if v == 1 { Ok(Version1) } else { Err(format!("trace version {v}: this contract reads version 1")) }
    }
}

impl From<Version1> for u32 {
    fn from(_: Version1) -> u32 {
        1
    }
}

/// One run of the parser over the examples.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TraceDoc {
    /// Always 1.
    pub version: Version1,
    /// Always [`Phase::Run`]. A module that fails to compile prints no
    /// document. A parser that throws on an example gives that example
    /// [`Status::Exception`]. Only an asynchronous exception (the interrupt
    /// of a cancel) stops the output midway, so the line has no END marker
    /// and there is no document. A stack overflow isn't an exception: it
    /// ends the worker, which reports a crash.
    pub phase: Phase,
    /// One entry per example, in the order given.
    pub examples: Vec<Example>,
}

/// The document's phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    /// The parser ran on every example.
    Run,
}

/// The parser's run on one example.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Example {
    /// The example, as given.
    pub input: String,
    /// Whether the parse succeeded, failed or threw.
    pub status: Status,
    /// On success, `show` of the result, cut to the run's limit (default
    /// 200 characters; a cut value ends in `...`). `null` on failure or an
    /// exception; the key is never left out.
    #[serde(deserialize_with = "Option::deserialize")]
    pub value: Option<String>,
    /// Code points consumed: on success, where the parser stopped; on
    /// failure, how far it got; on an exception, as on success if the trace
    /// was kept (see [`Example::exception`]), else 0.
    pub consumed: u64,
    /// The committed spans: labelled parsers that succeeded on the path the
    /// parse finally took, as a flat list in input order, each span before
    /// the spans inside it (see [`Span::depth`]). Children lie within
    /// their parent. Spans of abandoned branches are not here, and on
    /// failure there are none.
    pub spans: Vec<Span>,
    /// Every attempt, in the order it happened, backtracked ones included.
    pub attempts: Vec<Attempt>,
    /// The parse error; present exactly when `status` is `fail`, `null`
    /// otherwise. The key is never left out.
    #[serde(deserialize_with = "Option::deserialize")]
    pub error: Option<ParseError>,
    /// The exception's text, cut to 2000 code points (with `...`), present
    /// exactly when `status` is `exception`; the key is left out otherwise.
    /// For `error "..."` it is the message alone, which GHC and the browser
    /// give alike; for others it is the runtime's `displayException`, which
    /// can differ between the two.
    ///
    /// The exception came from the parse, the value's `show` or the error.
    /// If the trace could still be read (when only the value threw),
    /// `consumed`, `spans`, `attempts` and `truncated` are as for a success;
    /// otherwise they are 0, empty and `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exception: Option<String>,
    /// The trace hit its cap: at most that many events (default 2000), and
    /// separately at most that many spans, are kept. The result and error
    /// are complete either way.
    ///
    /// `attempts` is then the first events of the run. They usually reach
    /// the cap well before the spans do, so `spans` may be complete.
    /// Spans are recorded as each label ends, children before parents, so
    /// the span cap drops the outermost spans first. Their children then
    /// appear at the top level of `spans`. The flag is also set when a
    /// branch that was later abandoned went past the span cap. In that
    /// case the spans that remain can be complete.
    pub truncated: bool,
}

/// Whether a parse succeeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// The parser returned a value.
    Ok,
    /// The parser failed.
    Fail,
    /// The parser, or `show` of its value, threw (`error`, `undefined`, a
    /// `many` of a parser that accepts nothing). The other examples of the
    /// run are not affected.
    Exception,
}

/// A labelled parser that succeeded, as `[start, end)` in code points.
///
/// The spans of an example are one flat list in input order, each span
/// before the spans inside it, and `depth` says how they nest. They are not
/// nested objects, so that reading, copying, comparing and dropping a trace
/// never recurses as deep as the labels nest: a grammar nests them as deep
/// as its input does. [`SpanIndex`] gives the tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    /// The label (`<?>`, `label`; several `labels` joined by " or ").
    pub name: String,
    /// Where it started.
    pub start: u64,
    /// Where it ended; equal to `start` when it consumed nothing.
    pub end: u64,
    /// 0 for a span at the top, one more than its parent's otherwise. A
    /// span's parent is the nearest span before it with a smaller depth.
    pub depth: u32,
}

/// The tree over an example's flat spans: for each span, its parent and
/// where its subtree ends. Built in one pass with no recursion, and
/// defined for any list: the spans inside span `i` are the ones after it,
/// up to the next whose depth is not greater than `i`'s.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SpanIndex {
    /// `parent[i]`: the span around span `i`; `None` at the top.
    parent: Vec<Option<usize>>,
    /// `end[i]`: one past the last span inside span `i`.
    end: Vec<usize>,
}

impl SpanIndex {
    /// The index of `spans`.
    ///
    /// # Why it is right, for every length
    ///
    /// The loop reads the spans in order and keeps `open`: the spans whose
    /// subtree hasn't ended yet. After it has read spans `0..i`:
    ///
    /// 1. `open` holds exactly the spans `k < i` that every span in
    ///    `k + 1..i` is deeper than, in increasing order;
    /// 2. so along `open` the depths strictly increase too (each one's
    ///    successor came later, so is deeper than it);
    /// 3. every `k < i` has its parent: the nearest span before it with a
    ///    smaller depth;
    /// 4. every `k < i` not in `open` has its end: the first span after it
    ///    whose depth is not greater; one still in `open` has `n`.
    ///
    /// *Base*, `i = 0`: nothing read, `open` empty, every end `n`.
    ///
    /// *Step*, reading span `i` of depth `d`. The loop pops from the top
    /// while the top's depth is `>= d`; by (2) that removes exactly the
    /// open spans with depth `>= d`.
    ///
    /// - Ends: a popped `k` has every span in `k + 1..i` deeper than it, by
    ///   (1), and `i` is not, so `i` is its end (4). The other ends don't
    ///   change.
    /// - Parent: let `p` be the nearest span before `i` with depth `< d`.
    ///   Every span in `p + 1..i` has depth `>= d > depth(p)`, so `p` is
    ///   open (1) and stays. Every open span after `p` lies in `p + 1..i`,
    ///   so has depth `>= d` and was popped. So `p` is the new top, and
    ///   `parent[i] = p` (3). With no such `p`, every span before `i` has
    ///   depth `>= d`, everything is popped, and `parent[i] = None`.
    /// - Open: after pushing `i`, `open` is the spans `k <= i` with every
    ///   span in `k + 1..=i` deeper: the `k < i` that stayed (open, and
    ///   `i` deeper than them), then `i` itself on top. That is (1).
    ///
    /// *End*, `i = n`: every parent is right (3). A span still open has no
    /// later span that isn't deeper, so its end is `n` by definition, which
    /// it has; the others are right by (4). [`Self::children`] and
    /// [`Self::roots`] jump from sibling to sibling by `end`, and
    /// [`Self::lineage`] climbs by `parent`, so they are right when those
    /// are.
    ///
    /// Each span is pushed once and popped at most once, so it is O(n),
    /// and nothing recurses. `src/proofs.rs` checks all of this with Kani
    /// for up to four spans; a unit test checks (1) to (4) after every
    /// span of long lists.
    #[must_use]
    pub fn new(spans: &[Span]) -> Self {
        Self::build(spans, |_, _, _, _| {})
    }

    /// [`Self::new`]'s loop, calling `step(i, open, parent, end)` before
    /// the first span and after each, with `i` spans read: a test checks
    /// the invariant there. `new` passes a `step` that does nothing.
    fn build(spans: &[Span], mut step: impl FnMut(usize, &[usize], &[Option<usize>], &[usize])) -> Self {
        let n = spans.len();
        let mut parent = vec![None; n];
        let mut end = vec![n; n];
        // The spans around the current one, outermost first.
        let mut open: Vec<usize> = Vec::new();
        step(0, &open, &parent, &end);
        for (i, s) in spans.iter().enumerate() {
            while let Some(&top) = open.last() {
                if spans[top].depth < s.depth {
                    break;
                }
                end[top] = i;
                open.pop();
            }
            parent[i] = open.last().copied();
            open.push(i);
            step(i + 1, &open, &parent, &end);
        }
        Self { parent, end }
    }

    /// How many spans it covers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.end.len()
    }

    /// Whether it covers no spans.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.end.is_empty()
    }

    /// The span around span `i`; `None` at the top or when there is no
    /// span `i`.
    #[must_use]
    pub fn parent(&self, i: usize) -> Option<usize> {
        self.parent.get(i).copied().flatten()
    }

    /// One past the last span inside span `i` (`i + 1` when it has none).
    /// For an `i` that is no span, the number of spans.
    #[must_use]
    pub fn end(&self, i: usize) -> usize {
        self.end.get(i).copied().unwrap_or(self.end.len())
    }

    /// The spans at the top, in input order.
    #[must_use]
    pub fn roots(&self) -> Siblings<'_> {
        Siblings { index: self, next: 0, stop: self.end.len() }
    }

    /// The spans directly inside span `i`, in input order.
    #[must_use]
    pub fn children(&self, i: usize) -> Siblings<'_> {
        let stop = self.end(i);
        Siblings { index: self, next: i.saturating_add(1).min(stop), stop }
    }

    /// Span `i` and the spans around it, outermost first; empty when
    /// there is no span `i`.
    #[must_use]
    pub fn lineage(&self, i: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut at = (i < self.len()).then_some(i);
        while let Some(k) = at {
            out.push(k);
            at = self.parent(k);
        }
        out.reverse();
        out
    }

    /// How many spans are around span `i`: 0 at the top. This is the
    /// span's depth in the tree, which is its `depth` field whenever the
    /// list is what the harness prints.
    #[must_use]
    pub fn depths(&self) -> Vec<usize> {
        let mut out = vec![0; self.len()];
        for i in 0..self.len() {
            // A parent comes before its children, so its depth is known.
            if let Some(p) = self.parent[i] {
                out[i] = out[p] + 1;
            }
        }
        out
    }
}

/// Spans next to each other in the tree: see [`SpanIndex::roots`] and
/// [`SpanIndex::children`].
#[derive(Debug, Clone)]
pub struct Siblings<'a> {
    index: &'a SpanIndex,
    next: usize,
    stop: usize,
}

impl Iterator for Siblings<'_> {
    type Item = usize;
    fn next(&mut self) -> Option<usize> {
        if self.next >= self.stop {
            return None;
        }
        let i = self.next;
        // A subtree ends after its own span, so this always moves on.
        self.next = self.index.end(i).max(i + 1);
        Some(i)
    }
}

/// One event of the attempt log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attempt {
    /// What happened.
    pub ev: Event,
    /// For a label's events, the label. For a token event, the token as
    /// the parser shows it: the token it saw for a one-token parser (""
    /// at the end of input), the string it expected for `string`. For
    /// `rewind` and `commit`, the innermost label around the `try` or
    /// `<|>` ("" at top level).
    pub label: String,
    /// Where the labelled parser, the token parser, the `try` or the `<|>`
    /// started.
    pub at: u64,
    /// Absent for `enter`, present for every other event. For `ok`, where
    /// the parser stopped. For the failures, `rewind` and `commit`, the
    /// offset of the parse error. That can lie past `at` even for
    /// `fail-empty`, when the error was merged from an earlier parser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u64>,
    /// How many labels enclose the event. A label's `enter` and its `ok`
    /// or failure share one depth, and the events inside it are one
    /// deeper. Labels nest: each `enter` is closed by the next unclosed
    /// `ok`, `fail-empty` or `fail-consumed` at its depth, unless the
    /// trace is truncated first.
    pub depth: u32,
    /// The event belongs to a single token parser (`char`, `string`,
    /// `satisfy`...) rather than a label. Present, and true, only then;
    /// token events are logged only when the run asks for them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub token: bool,
}

/// The kinds of attempt event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Event {
    /// A labelled parser started.
    Enter,
    /// It succeeded.
    Ok,
    /// It failed without consuming input, so `<|>` may try the next choice.
    FailEmpty,
    /// It failed after consuming input.
    FailConsumed,
    /// `try` turned a consuming failure into an empty one: the parse goes
    /// back to `at`.
    Rewind,
    /// `<|>` did not try its right side, because the left side failed after
    /// consuming. `at` is where the choice started.
    Commit,
}

impl Event {
    /// Whether an attempt with this event carries `end`: all but `enter`.
    pub fn has_end(self) -> bool {
        self != Event::Enter
    }
}

/// A parse error, as parsec reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParseError {
    /// Code points before the error.
    pub offset: u64,
    /// parsec's line, from 1. Signed: a parser can set any `Int` with
    /// `setPosition`, 0 and negative ones too.
    pub line: i64,
    /// parsec's column, from 1 (a tab moves it to the next multiple of 8,
    /// plus 1). Signed, as `line` is.
    pub column: i64,
    /// What was found, as parsec would print after "unexpected"; at most
    /// one entry unless `unexpected` was called more than once.
    pub unexpected: Vec<String>,
    /// What would have been accepted, without duplicates or empties.
    pub expected: Vec<String>,
    /// Messages from `fail`, without duplicates or empties.
    pub messages: Vec<String>,
    /// parsec's own rendering, `show` of the error.
    pub rendered: String,
}

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod invariant;
