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
//! are UTF-8 JSON: the harness escapes `"`, `\`, control characters and `@`
//! (as `\u0040`, so no string can contain a marker) and writes every other
//! character raw.

use serde::{Deserialize, Serialize};

/// One run of the parser over the examples.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TraceDoc {
    /// Always 1 for this contract.
    pub version: u32,
    /// Always [`Phase::Run`]: the harness prints a document only after the
    /// module compiled and the run finished.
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
    /// 200 characters; a cut value ends in `...`). `None` on failure.
    pub value: Option<String>,
    /// Code points consumed: on success, where the parser stopped; on
    /// failure, how far it got.
    pub consumed: u64,
    /// The committed spans: labelled parsers that succeeded on the path the
    /// parse finally took. Siblings are in input order, children lie
    /// within their parent. Spans of abandoned branches are not here.
    pub spans: Vec<Span>,
    /// Every attempt, in the order it happened, backtracked ones included.
    pub attempts: Vec<Attempt>,
    /// The parse error; `None` exactly when `status` is `ok`.
    pub error: Option<ParseError>,
    /// The trace hit its cap (default 10000 events and spans): `spans` and
    /// `attempts` stop early. The result and error are still complete.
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
    /// The label of the parser it happened to.
    pub label: String,
    /// Where that parser started.
    pub at: u64,
    /// Where it stopped: present exactly for `ok`, `fail-empty` and
    /// `fail-consumed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u64>,
    /// Nesting depth: 0 for an outermost label.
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
    /// Whether an attempt with this event carries `end`.
    pub fn has_end(self) -> bool {
        matches!(self, Event::Ok | Event::FailEmpty | Event::FailConsumed)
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
