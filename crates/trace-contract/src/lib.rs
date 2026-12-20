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
    /// document. A parser that throws stops the output midway, so the line
    /// has no END marker and there is no document either.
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
    /// Whether the parse succeeded.
    pub status: Status,
    /// On success, `show` of the result, cut to the run's limit (default
    /// 200 characters; a cut value ends in `...`). `null` on failure; the
    /// key is never left out.
    #[serde(deserialize_with = "Option::deserialize")]
    pub value: Option<String>,
    /// Code points consumed: on success, where the parser stopped; on
    /// failure, how far it got.
    pub consumed: u64,
    /// The committed spans: labelled parsers that succeeded on the path the
    /// parse finally took. Siblings are in input order, children lie
    /// within their parent. Spans of abandoned branches are not here, and
    /// on failure there are none.
    pub spans: Vec<Span>,
    /// Every attempt, in the order it happened, backtracked ones included.
    pub attempts: Vec<Attempt>,
    /// The parse error; `null` exactly when `status` is `ok`. The key is
    /// never left out.
    #[serde(deserialize_with = "Option::deserialize")]
    pub error: Option<ParseError>,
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
}

/// A labelled parser that succeeded, as `[start, end)` in code points.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    /// The label (`<?>`, `label`; several `labels` joined by " or ").
    pub name: String,
    /// Where it started.
    pub start: u64,
    /// Where it ended; equal to `start` when it consumed nothing.
    pub end: u64,
    /// Labelled parsers that succeeded inside it, in input order.
    pub children: Vec<Span>,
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
    /// parsec's line, from 1.
    pub line: u64,
    /// parsec's column, from 1 (a tab moves it to the next multiple of 8,
    /// plus 1).
    pub column: u64,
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
