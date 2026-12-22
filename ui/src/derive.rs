//! Data derived from the trace for the panels (ui/CONTRACT.md, "Derived
//! data"; docs/interface.md, sections 1, 2.4, 3 and 5). Owned by agent D.
//!
//! This is a port of the `<script id="derive">` block of
//! `ui/design/phase4/index.html`. The test at the bottom prints the same
//! lines as `ui/design/phase4/check.cjs` and compares them with
//! `ui/design/phase4/explain-reference.txt`.
//!
//! Every offset here counts code points, as the trace does, except where a
//! function says UTF-16: those convert with [`cp_to_utf16`] or [`Utf16`],
//! the only places besides the JS bridge that convert.
//!
//! Pure: no Leptos and no browser, so it builds and tests natively
//! (`cargo test -p ui`).

#![cfg_attr(
    target_arch = "wasm32",
    allow(
        dead_code,
        reason = "the whole derived-data API; the test-string editor (agent B) uses the marks as it lands"
    )
)]

use crate::bridge::marks::{Mark, Text};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use trace_contract::{Attempt, Event, Example, ParseError, Span, SpanIndex, Status};

/// The UTF-16 offset of code point `cp` in `text`, clamped to the end. The
/// trace counts code points; CodeMirror counts UTF-16 units. This and the
/// JS bridge are the only places that convert.
#[must_use]
pub fn cp_to_utf16(text: &str, cp: u64) -> usize {
    text.chars().take(usize::try_from(cp).unwrap_or(usize::MAX)).map(char::len_utf16).sum()
}

/// Code point to UTF-16 conversion for many offsets into one text.
pub struct Utf16 {
    /// `prefix[i]` is the UTF-16 offset of code point `i`.
    prefix: Vec<usize>,
}

impl Utf16 {
    /// The table for `text`.
    #[must_use]
    pub fn new(text: &str) -> Self {
        let mut prefix = Vec::with_capacity(text.len() + 1);
        let mut at = 0;
        prefix.push(0);
        for c in text.chars() {
            at += c.len_utf16();
            prefix.push(at);
        }
        Self { prefix }
    }

    /// The UTF-16 offset of code point `cp`, clamped to the end.
    #[must_use]
    pub fn at(&self, cp: u64) -> usize {
        let i = usize::try_from(cp).unwrap_or(usize::MAX).min(self.prefix.len() - 1);
        self.prefix[i]
    }
}

/// A span: its index in the example's `spans`.
pub type SpanId = usize;

/// An index into [`AttemptTree::nodes`]. The root is [`ROOT`].
pub type NodeId = usize;

/// The root of every attempt tree.
pub const ROOT: NodeId = 0;

// ------------------------------------------------------------------ spans

/// Labels hidden in the test string and the span tree by default (their
/// children are shown in their place): `ui/design/DESIGN.md`, highlight
/// rule 2.
pub const QUIET_LABELS: [&str; 2] = ["white space", "space"];

/// One span of the span tree, flattened in document order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlatSpan {
    /// Its index in the example's `spans`.
    pub id: SpanId,
    /// The label.
    pub name: String,
    /// Start, code points.
    pub start: u64,
    /// End, code points.
    pub end: u64,
    /// 1 for a top-level span, plus one per enclosing span.
    pub depth: usize,
    /// Shown in the test string and the tree: not empty and not quiet.
    pub shown: bool,
    /// 1 plus the number of shown ancestors: the colour depth
    /// ([`depth_attr`]). Meaningful only when `shown`.
    pub shown_depth: usize,
}

/// The spans in document order, with their depths.
#[must_use]
pub fn flatten_spans(spans: &[Span]) -> Vec<FlatSpan> {
    let index = SpanIndex::new(spans);
    let mut out: Vec<FlatSpan> = Vec::with_capacity(spans.len());
    for (id, s) in spans.iter().enumerate() {
        let shown = s.end > s.start && !QUIET_LABELS.contains(&s.name.as_str());
        // A parent comes before its children, so it is already in `out`.
        let (depth, shown_above) = match index.parent(id) {
            Some(p) => (out[p].depth + 1, out[p].shown_depth - 1 + usize::from(out[p].shown)),
            None => (1, 0),
        };
        out.push(FlatSpan {
            id,
            name: s.name.clone(),
            start: s.start,
            end: s.end,
            depth,
            shown,
            shown_depth: shown_above + 1,
        });
    }
    out
}

/// One row of the span tree: a shown span, in document order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    /// The span.
    pub id: SpanId,
    /// The row of its nearest shown ancestor: a hidden span's children move
    /// up to its parent.
    pub parent: Option<usize>,
    /// 0 for a row with no shown ancestor, plus one per shown ancestor.
    pub level: usize,
    /// Some row has this one as its parent.
    pub has_kids: bool,
}

/// The span tree's rows: the shown spans of `flat` (from
/// [`flatten_spans`] of `spans`), each with its nearest shown ancestor.
/// One pass with a stack of open rows; nothing recurses.
#[must_use]
pub fn tree_rows(spans: &[Span], flat: &[FlatSpan]) -> Vec<TreeRow> {
    let index = SpanIndex::new(spans);
    let mut rows: Vec<TreeRow> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    for f in flat.iter().filter(|f| f.shown) {
        // Close the rows whose subtree ended before this span.
        while open.last().is_some_and(|&r| f.id >= index.end(rows[r].id)) {
            open.pop();
        }
        let parent = open.last().copied();
        if let Some(p) = parent {
            rows[p].has_kids = true;
        }
        open.push(rows.len());
        rows.push(TreeRow { id: f.id, parent, level: open.len() - 1, has_kids: false });
    }
    rows
}

/// For each row of [`tree_rows`], whether it is hidden because a row above
/// it is collapsed.
#[must_use]
pub fn hidden_rows(rows: &[TreeRow], collapsed: &HashSet<SpanId>) -> Vec<bool> {
    let mut hidden: Vec<bool> = Vec::with_capacity(rows.len());
    for r in rows {
        // A parent comes before its children, so its answer is known.
        let h = r.parent.is_some_and(|p| hidden[p] || collapsed.contains(&rows[p].id));
        hidden.push(h);
    }
    hidden
}

/// `data-depth` for a span depth (1 for top level): `((depth - 1) mod 8) + 1`,
/// from 1 to 8. The test string, the tree swatch and the breadcrumb swatch
/// all use it.
#[must_use]
pub fn depth_attr(depth: usize) -> usize {
    (depth.max(1) - 1) % 8 + 1
}

/// The innermost non-empty span containing code point `o` (zero-width spans
/// never win).
#[must_use]
pub fn span_at(flat: &[FlatSpan], o: u64) -> Option<&FlatSpan> {
    let mut best: Option<&FlatSpan> = None;
    for f in flat {
        let inside = f.start != f.end && o >= f.start && o < f.end;
        if inside && best.is_none_or(|b| f.depth >= b.depth) {
            best = Some(f);
        }
    }
    best
}

/// How many levels of span marks the test string nests. CodeMirror draws a
/// mark inside its parent's element and recurses once per level while it
/// syncs the DOM, so a few thousand nested marks overflow the JS stack.
/// Colours repeat every 8 levels, so no level past this one would look
/// different anyway.
pub const MARK_DEPTH_CAP: usize = 32;

/// The span marks for the test string, UTF-16, in two layers: the
/// [`base`](Self::base) marks, made once per trace, and the few
/// [`picked`](Self::picked) ones that the selection and the hover change.
/// The editor puts a picked mark in place of the base mark of the same span
/// (`bridge::marks::combine`), so a hover rebuilds two marks, not
/// thousands.
pub struct SpanMarks {
    conv: Utf16,
    flat: Vec<FlatSpan>,
    base: Arc<Vec<Mark>>,
}

impl SpanMarks {
    /// The layers for an example's input and spans.
    #[must_use]
    pub fn new(input: &str, spans: &[Span]) -> Self {
        let conv = Utf16::new(input);
        let flat = flatten_spans(spans);
        let base = flat
            .iter()
            .filter(|f| f.shown && f.shown_depth <= MARK_DEPTH_CAP)
            .map(|f| span_mark(&conv, f, ""))
            .collect();
        Self { conv, flat, base: Arc::new(base) }
    }

    /// Every span mark with neither state, outer spans first. Empty and
    /// quiet spans are left out, and so are spans more than
    /// [`MARK_DEPTH_CAP`] shown levels down (the tree still lists them).
    /// Each gets `p101-span`, `data-depth` (from the shown depth),
    /// `data-span` (the span's index, as `shell::span_key` writes it),
    /// `data-label` and `data-range` (`3–7`, for the hover card).
    #[must_use]
    pub fn base(&self) -> &Arc<Vec<Mark>> {
        &self.base
    }

    /// The marks of the selected and the hovered span, as [`base`](Self::base)
    /// makes them plus `is-selected` or `is-hovered`; a span past the depth
    /// cap too, so a pick deep in the tree still shows.
    #[must_use]
    pub fn picked(&self, selected: Option<SpanId>, hovered: Option<SpanId>) -> Vec<Mark> {
        let mut ids: Vec<SpanId> = selected.into_iter().chain(hovered).collect();
        ids.sort_unstable();
        ids.dedup();
        ids.into_iter()
            .filter_map(|id| self.flat.get(id))
            .filter(|f| f.shown)
            .map(|f| {
                let mut state = String::new();
                if selected == Some(f.id) {
                    state.push_str(" is-selected");
                }
                if hovered == Some(f.id) {
                    state.push_str(" is-hovered");
                }
                span_mark(&self.conv, f, &state)
            })
            .collect()
    }
}

/// One span's mark, its class `p101-span` then `state`.
fn span_mark(conv: &Utf16, f: &FlatSpan, state: &str) -> Mark {
    const DEPTHS: [&str; 8] = ["1", "2", "3", "4", "5", "6", "7", "8"];
    let class: Text = if state.is_empty() { "p101-span".into() } else { format!("p101-span{state}").into() };
    Mark::new(conv.at(f.start), conv.at(f.end), class)
        .attr("data-depth", DEPTHS[depth_attr(f.shown_depth) - 1])
        .attr("data-span", crate::shell::span_key(f.id))
        .attr("data-label", f.name.clone())
        .attr("data-range", range_text(f.start, f.end))
}

/// The span marks in one list, as the editor drew them before they came in
/// two layers: what [`SpanMarks`] must add up to.
#[cfg(test)]
pub fn highlight_marks(
    input: &str,
    spans: &[Span],
    selected: Option<SpanId>,
    hovered: Option<SpanId>,
) -> Vec<Mark> {
    let conv = Utf16::new(input);
    flatten_spans(spans)
        .into_iter()
        .filter(|f| {
            f.shown && (f.shown_depth <= MARK_DEPTH_CAP || selected == Some(f.id) || hovered == Some(f.id))
        })
        .map(|f| {
            let mut class = String::from("p101-span");
            if selected == Some(f.id) {
                class.push_str(" is-selected");
            }
            if hovered == Some(f.id) {
                class.push_str(" is-hovered");
            }
            Mark::new(conv.at(f.start), conv.at(f.end), class)
                .attr("data-depth", depth_attr(f.shown_depth).to_string())
                .attr("data-span", crate::shell::span_key(f.id))
                .attr("data-label", f.name.clone())
                .attr("data-range", range_text(f.start, f.end))
        })
        .collect()
}

/// The error caret for a failed parse, as a UTF-16 offset into `input`.
/// Always `error.offset`, never an event's `end` (docs/interface.md, G7).
#[must_use]
pub fn error_caret(input: &str, error: &ParseError) -> usize {
    cp_to_utf16(input, error.offset)
}

/// What the status bar and Match information show for one example.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusLine {
    /// Parsed or failed.
    pub status: Status,
    /// Every span, empty and quiet ones included.
    pub spans: usize,
    /// Spans hidden in the test string (empty or quiet).
    pub hidden_spans: usize,
    /// Events in the attempt log.
    pub attempts: usize,
    /// Code points consumed.
    pub consumed: u64,
    /// Code points in the input.
    pub length: u64,
    /// The trace hit its cap.
    pub truncated: bool,
}

/// `ok`, `fail` or `exception`, as the trace writes it.
#[must_use]
pub fn status_word(status: Status) -> &'static str {
    match status {
        Status::Ok => "ok",
        Status::Fail => "fail",
        Status::Exception => "exception",
    }
}

/// The counts for one example.
#[must_use]
pub fn summary(example: &Example) -> StatusLine {
    let flat = flatten_spans(&example.spans);
    StatusLine {
        status: example.status,
        spans: flat.len(),
        hidden_spans: flat.iter().filter(|f| !f.shown).count(),
        attempts: example.attempts.len(),
        consumed: example.consumed,
        length: example.input.chars().count() as u64,
        truncated: example.truncated,
    }
}

// ----------------------------------------------------------- attempt tree

/// What a node of the attempt tree is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    /// The root, around everything.
    Root,
    /// A labelled parser: an `enter` and its close.
    Label,
    /// One token event.
    Token,
    /// A `try` rewound.
    Rewind,
    /// A `<|>` committed.
    Commit,
}

/// How a label or token node ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Succeeded.
    Ok,
    /// Failed without consuming.
    FailEmpty,
    /// Failed after consuming.
    FailConsumed,
    /// No close was recorded (the log hit its cap).
    Open,
}

impl Outcome {
    /// Failed, either way.
    #[must_use]
    pub fn is_fail(self) -> bool {
        matches!(self, Self::FailEmpty | Self::FailConsumed)
    }

    fn of_event(ev: Event) -> Option<Self> {
        match ev {
            Event::Ok => Some(Self::Ok),
            Event::FailEmpty => Some(Self::FailEmpty),
            Event::FailConsumed => Some(Self::FailConsumed),
            Event::Enter | Event::Rewind | Event::Commit => None,
        }
    }
}

/// One node of the attempt tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// Its index in [`AttemptTree::nodes`].
    pub id: NodeId,
    /// What it is.
    pub kind: NodeKind,
    /// The label, token text, or (for markers) the enclosing label.
    pub label: String,
    /// Where it started.
    pub at: u64,
    /// Where it ended, once closed.
    pub end: Option<u64>,
    /// Labels around it; -1 for the root.
    pub depth: i64,
    /// How it ended; `None` for the root and the markers.
    pub outcome: Option<Outcome>,
    /// The `enter` event, for a label.
    pub enter: Option<usize>,
    /// The closing event (for a leaf, its only event).
    pub close: Option<usize>,
    /// Children, in order.
    pub children: Vec<NodeId>,
    /// The parent; `None` only for the root.
    pub parent: Option<NodeId>,
    /// A close with no matching enter.
    pub orphan: bool,
}

impl Node {
    /// A label or token, the kinds that can be alternatives.
    #[must_use]
    pub fn is_label_or_token(&self) -> bool {
        matches!(self.kind, NodeKind::Label | NodeKind::Token)
    }

    /// A rewind or commit marker.
    #[must_use]
    pub fn is_marker(&self) -> bool {
        matches!(self.kind, NodeKind::Rewind | NodeKind::Commit)
    }

    /// The event a click on this node opens: its close, else its enter.
    #[must_use]
    pub fn step(&self) -> Option<usize> {
        self.close.or(self.enter)
    }

    /// Its range, code points: `at` to `end` (or `at` while open).
    #[must_use]
    pub fn range(&self) -> (u64, u64) {
        (self.at, self.end.unwrap_or(self.at).max(self.at))
    }
}

/// The attempt log as a tree (docs/interface.md, 1.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttemptTree {
    /// Every node; index 0 is the root, then in creation order.
    pub nodes: Vec<Node>,
    /// The node each event belongs to.
    pub of_event: Vec<NodeId>,
}

impl AttemptTree {
    /// A node.
    #[must_use]
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id]
    }

    /// The labels around `id`, outermost first, without the root.
    #[must_use]
    pub fn ancestors(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut p = self.nodes[id].parent;
        while let Some(q) = p {
            if self.nodes[q].kind == NodeKind::Root {
                break;
            }
            out.push(q);
            p = self.nodes[q].parent;
        }
        out.reverse();
        out
    }

    /// `a` is a strict ancestor of `n`.
    fn inside(&self, n: NodeId, a: NodeId) -> bool {
        let mut p = self.nodes[n].parent;
        while let Some(q) = p {
            if q == a {
                return true;
            }
            p = self.nodes[q].parent;
        }
        false
    }

    /// Did node `id` consume input? A fail-consumed always did, even with
    /// `end == at` (parsec reports a failed `string` at its start).
    #[must_use]
    pub fn consumed(&self, id: NodeId) -> bool {
        let n = &self.nodes[id];
        n.outcome == Some(Outcome::FailConsumed)
            || (n.outcome == Some(Outcome::Ok) && n.end.is_some_and(|e| e > n.at))
    }

    /// Labels whose close was never recorded.
    #[must_use]
    pub fn open_count(&self) -> usize {
        self.nodes.iter().filter(|n| n.outcome == Some(Outcome::Open)).count()
    }
}

/// Builds the attempt tree of one example's log.
#[must_use]
pub fn attempt_tree(attempts: &[Attempt]) -> AttemptTree {
    let root = Node {
        id: ROOT,
        kind: NodeKind::Root,
        label: String::new(),
        at: 0,
        end: None,
        depth: -1,
        outcome: None,
        enter: None,
        close: None,
        children: Vec::new(),
        parent: None,
        orphan: false,
    };
    let mut nodes = vec![root];
    let mut of_event = Vec::with_capacity(attempts.len());
    let mut stack = vec![ROOT];
    for (i, a) in attempts.iter().enumerate() {
        let depth = i64::from(a.depth);
        let leaf =
            |nodes: &mut Vec<Node>, parent: NodeId, kind: NodeKind, outcome: Option<Outcome>, orphan| {
                let id = nodes.len();
                nodes.push(Node {
                    id,
                    kind,
                    label: a.label.clone(),
                    at: a.at,
                    end: a.end,
                    depth,
                    outcome,
                    enter: None,
                    close: Some(i),
                    children: Vec::new(),
                    parent: Some(parent),
                    orphan,
                });
                nodes[parent].children.push(id);
                id
            };
        let top = *stack.last().unwrap_or(&ROOT);
        if a.ev == Event::Enter {
            let id = nodes.len();
            nodes.push(Node {
                id,
                kind: NodeKind::Label,
                label: a.label.clone(),
                at: a.at,
                end: None,
                depth,
                outcome: Some(Outcome::Open),
                enter: Some(i),
                close: None,
                children: Vec::new(),
                parent: Some(top),
                orphan: false,
            });
            nodes[top].children.push(id);
            stack.push(id);
            of_event.push(id);
            continue;
        }
        if let (Some(outcome), false) = (Outcome::of_event(a.ev), a.token) {
            // Close the open label at this depth; anything deeper still open
            // is malformed and stays "open".
            while stack.len() > 1 && nodes[*stack.last().unwrap_or(&ROOT)].depth > depth {
                stack.pop();
            }
            let top = *stack.last().unwrap_or(&ROOT);
            let n = &mut nodes[top];
            if top != ROOT && n.depth == depth && n.label == a.label {
                n.outcome = Some(outcome);
                n.end = a.end;
                n.close = Some(i);
                stack.pop();
                of_event.push(top);
            } else {
                // An orphan close (no matching enter): keep it as a leaf.
                let id = leaf(&mut nodes, top, NodeKind::Label, Some(outcome), true);
                of_event.push(id);
            }
            continue;
        }
        let kind = if a.token {
            NodeKind::Token
        } else if a.ev == Event::Rewind {
            NodeKind::Rewind
        } else {
            NodeKind::Commit
        };
        let outcome = if a.token { Outcome::of_event(a.ev) } else { None };
        let id = leaf(&mut nodes, top, kind, outcome, false);
        of_event.push(id);
    }
    AttemptTree { nodes, of_event }
}

// -------------------------------------------------------------- step view

/// The range an event is about, and its tone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subject {
    /// Start, code points.
    pub from: u64,
    /// End, code points.
    pub to: u64,
    /// The event, which sets the colour.
    pub tone: Event,
}

/// What one debugger step shows (docs/interface.md, 2.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepView {
    /// The input cursor after the event, code points.
    pub pos: u64,
    /// The range the event is about.
    pub subject: Subject,
    /// The labels open after the event, outermost first.
    pub open: Vec<NodeId>,
    /// From the innermost open label's start to `pos`.
    pub progress: Option<(u64, u64)>,
}

/// The view of step `i` (an index into `attempts`).
#[must_use]
pub fn step_view(tree: &AttemptTree, attempts: &[Attempt], i: usize) -> StepView {
    let a = &attempts[i];
    let n = tree.of_event[i];
    let end = a.end.unwrap_or(a.at);
    let (pos, to) = match a.ev {
        Event::Enter => (a.at, a.at),
        Event::Ok | Event::FailConsumed | Event::Commit => (end, end),
        Event::FailEmpty | Event::Rewind => (a.at, end),
    };
    let mut open = tree.ancestors(n);
    if a.ev == Event::Enter {
        open.push(n);
    }
    let progress = open.last().map(|&o| {
        let at = tree.nodes[o].at;
        (at, at.max(pos))
    });
    StepView { pos, subject: Subject { from: a.at, to, tone: a.ev }, open, progress }
}

/// The step where the final error became final: walking back from the end
/// over failures and markers whose `end` is the error offset. The last event
/// if there are none; `None` for a success or an empty log.
#[must_use]
pub fn error_step(example: &Example) -> Option<usize> {
    let err = example.error.as_ref()?;
    if example.attempts.is_empty() {
        return None;
    }
    let mut k = None;
    for (i, a) in example.attempts.iter().enumerate().rev() {
        if matches!(a.ev, Event::Ok | Event::Enter) || a.end != Some(err.offset) {
            break;
        }
        k = Some(i);
    }
    Some(k.unwrap_or(example.attempts.len() - 1))
}

// ------------------------------------------------------------ span → node

/// The attempt node behind each span: the last `ok` label node with the
/// same name, start, end and depth (depth ignored when truncated).
#[must_use]
pub fn span_node(example: &Example, tree: &AttemptTree) -> BTreeMap<SpanId, NodeId> {
    let mut with_depth: HashMap<(&str, u64, u64, i64), NodeId> = HashMap::new();
    let mut without: HashMap<(&str, u64, u64), NodeId> = HashMap::new();
    for n in &tree.nodes {
        if n.kind == NodeKind::Label
            && n.outcome == Some(Outcome::Ok)
            && let Some(end) = n.end
        {
            with_depth.insert((n.label.as_str(), n.at, end, n.depth), n.id);
            without.insert((n.label.as_str(), n.at, end), n.id);
        }
    }
    let mut out = BTreeMap::new();
    let depths = SpanIndex::new(&example.spans).depths();
    for (id, s) in example.spans.iter().enumerate() {
        let found = if example.truncated {
            without.get(&(s.name.as_str(), s.start, s.end))
        } else {
            with_depth.get(&(s.name.as_str(), s.start, s.end, i64::try_from(depths[id]).unwrap_or(i64::MAX)))
        };
        if let Some(&n) = found {
            out.insert(id, n);
        }
    }
    out
}

// ------------------------------------------------------------ error view

/// The labels that failed after consuming and carried the error out,
/// outermost first (docs/interface.md, 3.4).
#[must_use]
pub fn failure_chain(example: &Example, tree: &AttemptTree) -> Vec<NodeId> {
    let Some(err) = &example.error else { return Vec::new() };
    let off = err.offset;
    let mut chain = Vec::new();
    let mut level = ROOT;
    loop {
        let next = tree.nodes[level].children.iter().copied().rfind(|&c| {
            let n = &tree.nodes[c];
            n.kind == NodeKind::Label && n.outcome == Some(Outcome::FailConsumed) && n.end == Some(off)
        });
        let Some(next) = next else { break };
        chain.push(next);
        level = next;
    }
    chain
}

/// Why an alternative is, or is not, in parsec's expected list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Its label is in `error.expected`.
    Reported,
    /// A label or token inside it is ([`Alternative::via`]).
    Via,
    /// It only ended a loop or option inside a parser that succeeded.
    LoopEnd,
    /// An enclosing label at the offset is reported instead ([`Alternative::by`]).
    Replaced,
    /// A later parser failed after consuming input here.
    Superseded,
    /// Parsec merged it away.
    Dropped,
}

impl Reason {
    /// The reference's word for it.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Reported => "reported",
            Self::Via => "via",
            Self::LoopEnd => "loop-end",
            Self::Replaced => "replaced",
            Self::Superseded => "superseded",
            Self::Dropped => "dropped",
        }
    }

    /// In the message: reported or via.
    #[must_use]
    pub fn in_message(self) -> bool {
        matches!(self, Self::Reported | Self::Via)
    }
}

/// How an alternative ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AltOutcome {
    /// Succeeded without consuming.
    OkEmpty,
    /// Failed without consuming.
    FailEmpty,
    /// Failed after consuming.
    FailConsumed,
}

impl AltOutcome {
    /// The reference's word for it.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::OkEmpty => "ok-empty",
            Self::FailEmpty => "fail-empty",
            Self::FailConsumed => "fail-consumed",
        }
    }

    /// In a sentence.
    #[must_use]
    pub fn words(self) -> &'static str {
        match self {
            Self::OkEmpty => "matched nothing",
            Self::FailEmpty => "failed without consuming",
            Self::FailConsumed => "failed after consuming input",
        }
    }
}

/// One alternative tried at the error offset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alternative {
    /// Its node.
    pub node: NodeId,
    /// Its label.
    pub label: String,
    /// How it ended.
    pub outcome: AltOutcome,
    /// Why it is or is not in the message.
    pub reason: Reason,
    /// For [`Reason::Via`]: the reported label or token inside it.
    pub via: Option<NodeId>,
    /// For [`Reason::Replaced`]: the label around it reported instead.
    pub by: Option<NodeId>,
    /// 0 for one at the top of its group, plus one per alternative it ran
    /// inside.
    pub depth: usize,
}

/// Alternatives that ran inside one parent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AltGroup {
    /// The node they ran inside ([`ROOT`] for the top level).
    pub parent: NodeId,
    /// The alternatives in order, each followed by the ones inside it (with
    /// a greater `depth`): a flat list, so nothing that walks, copies or
    /// drops it recurses.
    pub alts: Vec<Alternative>,
}

impl AltGroup {
    /// The alternatives directly inside `alts[i]`.
    pub fn inner(&self, i: usize) -> impl Iterator<Item = &Alternative> {
        let d = self.alts[i].depth;
        self.alts[i + 1..].iter().take_while(move |a| a.depth > d).filter(move |a| a.depth == d + 1)
    }
}

/// The alternatives tried at one offset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alternatives {
    /// The offset.
    pub offset: u64,
    /// Grouped by parent, in order of appearance.
    pub groups: Vec<AltGroup>,
    /// Top-level alternatives.
    pub count: usize,
}

/// The first node below `n`, in document order, that is a reported label or
/// token starting at `offset`. A loop with a stack, not recursion: the tree
/// is as deep as the trace.
fn find_via(tree: &AttemptTree, expected: &HashSet<&str>, offset: u64, n: NodeId) -> Option<NodeId> {
    let mut todo: Vec<NodeId> = tree.nodes[n].children.iter().rev().copied().collect();
    while let Some(c) = todo.pop() {
        let cn = &tree.nodes[c];
        if cn.is_label_or_token() && expected.contains(cn.label.as_str()) && cn.at == offset {
            return Some(c);
        }
        todo.extend(cn.children.iter().rev());
    }
    None
}

/// The labels that started at `offset` and failed or matched nothing, each
/// with a [`Reason`] (docs/interface.md, 3.5).
#[must_use]
pub fn alternatives_at(example: &Example, tree: &AttemptTree, offset: u64) -> Alternatives {
    let expected: HashSet<&str> =
        example.error.as_ref().map(|e| e.expected.iter().map(String::as_str).collect()).unwrap_or_default();
    let pick = |n: &Node| {
        n.kind == NodeKind::Label
            && n.at == offset
            && n.outcome.is_some_and(|o| o.is_fail() || (o == Outcome::Ok && n.end == Some(n.at)))
    };
    let consumed_here: Vec<NodeId> = tree
        .nodes
        .iter()
        .filter(|n| {
            n.is_label_or_token() && n.outcome == Some(Outcome::FailConsumed) && n.end == Some(offset)
        })
        .map(|n| n.id)
        .collect();
    let make = |id: NodeId| -> Alternative {
        let n = &tree.nodes[id];
        let parent = &tree.nodes[n.parent.unwrap_or(ROOT)];
        let (mut via, mut by) = (None, None);
        let reason = if expected.contains(n.label.as_str()) {
            Reason::Reported
        } else if let Some(v) = find_via(tree, &expected, offset, id) {
            via = Some(v);
            Reason::Via
        } else if parent.kind == NodeKind::Label && parent.outcome == Some(Outcome::Ok) {
            Reason::LoopEnd
        } else if let Some(b) = tree.ancestors(id).into_iter().rev().find(|&a| {
            let an = &tree.nodes[a];
            an.at == offset && expected.contains(an.label.as_str())
        }) {
            by = Some(b);
            Reason::Replaced
        } else if consumed_here
            .iter()
            .any(|&c| tree.nodes[c].close > n.close && !tree.inside(c, id) && !tree.inside(id, c))
        {
            Reason::Superseded
        } else {
            Reason::Dropped
        };
        let outcome = match n.outcome {
            Some(Outcome::FailEmpty) => AltOutcome::FailEmpty,
            Some(Outcome::FailConsumed) => AltOutcome::FailConsumed,
            _ => AltOutcome::OkEmpty,
        };
        Alternative { node: id, label: n.label.clone(), outcome, reason, via, by, depth: 0 }
    };
    // The picked nodes in document order, each with the number of picked
    // nodes above it: a loop with a stack, not recursion.
    let mut picked: Vec<Alternative> = Vec::new();
    let mut todo: Vec<(NodeId, usize)> = vec![(ROOT, 0)];
    while let Some((n, depth)) = todo.pop() {
        let below = if pick(&tree.nodes[n]) {
            picked.push(Alternative { depth, ..make(n) });
            depth + 1
        } else {
            depth
        };
        todo.extend(tree.nodes[n].children.iter().rev().map(|&c| (c, below)));
    }
    let count = picked.iter().filter(|a| a.depth == 0).count();
    let mut groups: Vec<AltGroup> = Vec::new();
    // The group of the last top-level alternative: the inner ones go with it.
    let mut at = 0;
    for alt in picked {
        if alt.depth > 0 {
            groups[at].alts.push(alt);
            continue;
        }
        let parent = tree.nodes[alt.node].parent.unwrap_or(ROOT);
        if let Some(k) = groups.iter().position(|g| g.parent == parent) {
            at = k;
            groups[k].alts.push(alt);
        } else {
            at = groups.len();
            groups.push(AltGroup { parent, alts: vec![alt] });
        }
    }
    Alternatives { offset, groups, count }
}

/// What a rewind or commit marker is about (docs/interface.md, 3.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkerInfo {
    /// The body of the `try`, or the left side of the `<|>`.
    pub left: Vec<NodeId>,
    /// The last of `left` that consumed.
    pub last_consumer: Option<NodeId>,
    /// The last of `left` that failed.
    pub failed: Option<NodeId>,
    /// The first non-marker sibling after the marker.
    pub next: Option<NodeId>,
}

/// Explains marker `m`.
#[must_use]
pub fn explain_marker(tree: &AttemptTree, m: NodeId) -> MarkerInfo {
    let mn = &tree.nodes[m];
    let sibs = &tree.nodes[mn.parent.unwrap_or(ROOT)].children;
    let k = sibs.iter().position(|&s| s == m).unwrap_or(0);
    let mut left = Vec::new();
    for &s in sibs[..k].iter().rev() {
        let sn = &tree.nodes[s];
        if sn.is_marker() {
            if sn.at >= mn.at {
                continue;
            }
            break;
        }
        if sn.at < mn.at {
            break;
        }
        left.push(s);
    }
    left.reverse();
    let last_consumer = left.iter().copied().rfind(|&s| tree.consumed(s));
    let failed = left.iter().copied().rfind(|&s| tree.nodes[s].outcome.is_some_and(Outcome::is_fail));
    let next = sibs.get(k + 1..).unwrap_or_default().iter().copied().find(|&s| !tree.nodes[s].is_marker());
    MarkerInfo { left, last_consumer, failed, next }
}

/// Choice runs over every example of a run, keyed by the label the choice
/// ran in ("" at top level): for the "probably skipped" hint.
pub type ChoiceRuns = HashMap<String, Vec<Vec<String>>>;

fn rewound_after(tree: &AttemptTree, n: NodeId) -> bool {
    let nn = &tree.nodes[n];
    let sibs = &tree.nodes[nn.parent.unwrap_or(ROOT)].children;
    let k = sibs.iter().position(|&s| s == n).unwrap_or(0);
    for &s in sibs.get(k + 1..).unwrap_or_default() {
        let sn = &tree.nodes[s];
        if !sn.is_marker() {
            break;
        }
        if sn.kind == NodeKind::Rewind && sn.at <= nn.at {
            return true;
        }
    }
    false
}

/// Collects the choice runs of every tree of a run.
#[must_use]
pub fn choice_runs(trees: &[AttemptTree]) -> ChoiceRuns {
    let mut runs = ChoiceRuns::new();
    let add = |runs: &mut ChoiceRuns, key: &str, seq: &[NodeId], tree: &AttemptTree| {
        if seq.len() < 2 {
            return;
        }
        runs.entry(key.to_string())
            .or_default()
            .push(seq.iter().map(|&x| tree.nodes[x].label.clone()).collect());
    };
    for tree in trees {
        for n in &tree.nodes {
            let mut seq: Vec<NodeId> = Vec::new();
            for &c in n.children.iter().filter(|&&c| tree.nodes[c].kind == NodeKind::Label) {
                let cn = &tree.nodes[c];
                let extend = seq.last().is_some_and(|&l| {
                    let ln = &tree.nodes[l];
                    ln.at == cn.at
                        && ln.outcome != Some(Outcome::Ok)
                        && (ln.outcome != Some(Outcome::FailConsumed) || rewound_after(tree, l))
                });
                if extend {
                    seq.push(c);
                } else {
                    add(&mut runs, &n.label, &seq, tree);
                    seq = vec![c];
                }
            }
            add(&mut runs, &n.label, &seq, tree);
        }
    }
    runs
}

/// [`choice_runs`] of a run's examples (each one's attempts), building one
/// tree at a time: a long trace's trees, all at once, are a copy of the
/// whole trace.
#[must_use]
pub fn run_choice_runs<'a>(examples: impl IntoIterator<Item = &'a [Attempt]>) -> ChoiceRuns {
    let mut runs = ChoiceRuns::new();
    for attempts in examples {
        for (key, mut seqs) in choice_runs(std::slice::from_ref(&attempt_tree(attempts))) {
            runs.entry(key).or_default().append(&mut seqs);
        }
    }
    runs
}

/// The labels after `culprit` in any run under the commit's label.
#[must_use]
pub fn probably_skipped(runs: &ChoiceRuns, marker_label: &str, culprit: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in runs.get(marker_label).map(Vec::as_slice).unwrap_or_default() {
        if let Some(p) = s.iter().position(|l| l == culprit) {
            for l in &s[p + 1..] {
                if !out.contains(l) {
                    out.push(l.clone());
                }
            }
        }
    }
    out
}

// ------------------------------------------------------------ text helpers

fn show_char(c: char, out: &mut String) {
    match c {
        '\n' => out.push_str("\\n"),
        '\t' => out.push_str("\\t"),
        '\r' => out.push_str("\\r"),
        '"' => out.push_str("\\\""),
        '\\' => out.push_str("\\\\"),
        c if (c as u32) < 0x20 || c as u32 == 0x7f => {
            out.push('\\');
            out.push_str(&(c as u32).to_string());
        }
        c => out.push(c),
    }
}

/// A Haskell-style string literal of `cps[from..to]`, at most `max` code
/// points, the middle elided with `…`.
#[must_use]
pub fn quote_max(cps: &[char], from: u64, to: u64, max: usize) -> String {
    let len = cps.len();
    let from = usize::try_from(from).unwrap_or(len).min(len);
    let to = usize::try_from(to).unwrap_or(len).min(len);
    let s = if from < to { &cps[from..to] } else { &[][..] };
    let mut out = String::from("\"");
    if s.len() > max {
        let h = (max - 1) / 2;
        let tail = max - 1 - h;
        s[..h].iter().for_each(|&c| show_char(c, &mut out));
        out.push('\u{2026}');
        s[s.len() - tail..].iter().for_each(|&c| show_char(c, &mut out));
    } else {
        s.iter().for_each(|&c| show_char(c, &mut out));
    }
    out.push('"');
    out
}

/// [`quote_max`] with the default 28 code points.
#[must_use]
pub fn quote(cps: &[char], from: u64, to: u64) -> String {
    quote_max(cps, from, to, 28)
}

/// `at N` for an empty range, `from–to` otherwise.
#[must_use]
pub fn range_text(from: u64, to: u64) -> String {
    use std::fmt::Write;
    // Sized up front: a span mark has one each, and `format!` would grow
    // most of them once.
    let mut out = String::with_capacity(16);
    let _ = if from == to { write!(out, "at {from}") } else { write!(out, "{from}\u{2013}{to}") };
    out
}

/// Decodes a Haskell `show`n character or string literal for display
/// (`'\128578'` → `'🙂'`); anything else is returned as it is.
#[must_use]
pub fn unshow(x: &str) -> String {
    let quoted = x.chars().count() >= 2
        && ((x.starts_with('\'') && x.ends_with('\'')) || (x.starts_with('"') && x.ends_with('"')));
    if !quoted {
        return x.to_string();
    }
    let mut out = String::new();
    let mut it = x.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\\' && it.peek().is_some_and(char::is_ascii_digit) {
            let mut n: u32 = 0;
            while let Some(d) = it.peek().and_then(|d| d.to_digit(10)) {
                n = n.saturating_mul(10).saturating_add(d);
                it.next();
            }
            out.push(char::from_u32(n).unwrap_or('\u{fffd}'));
            // `\&` separates an escape from a following digit.
            let mut look = it.clone();
            if look.next() == Some('\\') && look.next() == Some('&') {
                it.next();
                it.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

// ------------------------------------------------------------ explanation

/// A piece of a sentence: views style each kind and never parse the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// Plain words.
    Str(String),
    /// A label: bold and underlined.
    Label(String),
    /// Quoted input, with its range.
    Text {
        /// The quoted text ([`quote`]).
        quoted: String,
        /// Start, code points.
        from: u64,
        /// End, code points.
        to: u64,
    },
    /// Code, in the code colour.
    Code(String),
}

/// One sentence of the explanation (docs/interface.md, 5.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sentence {
    /// The rule id, S1..S6, F1..F7 or X1..X2.
    pub rule: &'static str,
    /// 0 for the summary, then the indentation.
    pub level: usize,
    /// The words.
    pub parts: Vec<Part>,
    /// The range highlighted on hover, code points.
    pub from: u64,
    /// End of that range.
    pub to: u64,
    /// The span a click selects.
    pub span: Option<SpanId>,
    /// The node a click opens in the debugger.
    pub node: Option<NodeId>,
}

/// Parts as plain text, labels in brackets and code in backticks, as
/// `check.cjs` prints them.
#[must_use]
pub fn flat_text(parts: &[Part]) -> String {
    parts
        .iter()
        .map(|p| match p {
            Part::Str(s) => s.clone(),
            Part::Label(l) => format!("[{l}]"),
            Part::Text { quoted, .. } => quoted.clone(),
            Part::Code(c) => format!("`{c}`"),
        })
        .collect()
}

/// Parts as plain text, with no markup (for `aria-label`s).
#[must_use]
pub fn plain_text(parts: &[Part]) -> String {
    parts
        .iter()
        .map(|p| match p {
            Part::Str(s) | Part::Label(s) | Part::Code(s) => s.as_str(),
            Part::Text { quoted, .. } => quoted.as_str(),
        })
        .collect()
}

/// What `explain` needs from the whole run.
#[derive(Clone, Copy, Debug, Default)]
pub struct ExplainCtx<'a> {
    /// Choice runs over the run, for the "elsewhere" hint.
    pub runs: Option<&'a ChoiceRuns>,
    /// The run's value limit (0: none); `None` when it is not known, and
    /// then no value is said to be cut.
    pub limit: Option<u64>,
}

struct Parts<'c> {
    cps: &'c [char],
    v: Vec<Part>,
}

impl<'c> Parts<'c> {
    fn new(cps: &'c [char]) -> Self {
        Self { cps, v: Vec::new() }
    }
    fn s(&mut self, s: impl Into<String>) -> &mut Self {
        let s = s.into();
        if !s.is_empty() {
            self.v.push(Part::Str(s));
        }
        self
    }
    fn l(&mut self, s: &str) -> &mut Self {
        self.v.push(Part::Label(s.to_string()));
        self
    }
    fn t(&mut self, from: u64, to: u64) -> &mut Self {
        self.v.push(Part::Text { quoted: quote(self.cps, from, to), from, to });
        self
    }
    fn c(&mut self, s: &str) -> &mut Self {
        self.v.push(Part::Code(s.to_string()));
        self
    }
    /// Labels, consecutive repeats as `name ×k`, joined with ", " and " and ".
    fn labels(&mut self, labels: &[&str]) -> &mut Self {
        let c = compress(labels);
        let n = c.len();
        for (j, (name, k)) in c.into_iter().enumerate() {
            if j > 0 {
                self.s(if j == n - 1 { " and " } else { ", " });
            }
            self.compressed(name, k);
        }
        self
    }
    fn compressed(&mut self, name: &str, k: usize) -> &mut Self {
        self.l(name);
        if k > 1 {
            self.s(format!(" \u{d7}{k}"));
        }
        self
    }
    fn codes(&mut self, xs: &[String], last: &str) -> &mut Self {
        for (j, x) in xs.iter().enumerate() {
            if j > 0 {
                self.s(if j == xs.len() - 1 { last } else { ", " });
            }
            self.c(x);
        }
        self
    }
    fn take(&mut self) -> Vec<Part> {
        std::mem::take(&mut self.v)
    }
}

/// Consecutive repeats → `(name, k)`.
fn compress<'a>(labels: &[&'a str]) -> Vec<(&'a str, usize)> {
    let mut out: Vec<(&str, usize)> = Vec::new();
    for &l in labels {
        match out.last_mut() {
            Some((name, k)) if *name == l => *k += 1,
            _ => out.push((l, 1)),
        }
    }
    out
}

/// S3: siblings at the same offset tried just before an ok node.
fn tried_before(tree: &AttemptTree, n: NodeId) -> (Vec<&str>, Vec<&str>) {
    let nn = &tree.nodes[n];
    let sibs = &tree.nodes[nn.parent.unwrap_or(ROOT)].children;
    let k = sibs.iter().position(|&s| s == n).unwrap_or(0);
    let (mut failed, mut rewound) = (Vec::new(), Vec::new());
    for &s in sibs[..k].iter().rev() {
        let sn = &tree.nodes[s];
        if sn.is_marker() || sn.kind == NodeKind::Token {
            continue;
        }
        if sn.at != nn.at {
            break;
        }
        match sn.outcome {
            Some(Outcome::FailEmpty) => failed.push(sn.label.as_str()),
            Some(Outcome::FailConsumed) => rewound.push(sn.label.as_str()),
            _ => break,
        }
    }
    failed.reverse();
    rewound.reverse();
    (failed, rewound)
}

/// S4: a span's children and the unlabelled text between them.
fn contents(s: &Span, kids: &[&Span], p: &mut Parts<'_>) {
    enum Item<'a> {
        Gap(u64, u64),
        Name(&'a str, usize),
    }
    let mut at = s.start;
    let mut items: Vec<Item> = Vec::new();
    let mut empties: Vec<&str> = Vec::new();
    for c in kids {
        if c.start > at {
            items.push(Item::Gap(at, c.start));
        }
        if c.start == c.end {
            empties.push(&c.name);
        } else {
            match items.last_mut() {
                Some(Item::Name(name, k)) if !c.name.is_empty() && *name == c.name => *k += 1,
                _ => items.push(Item::Name(&c.name, 1)),
            }
        }
        at = at.max(c.end);
    }
    if s.end > at {
        items.push(Item::Gap(at, s.end));
    }
    let n = items.len();
    for (j, it) in items.iter().enumerate() {
        if j > 0 {
            p.s(if j == n - 1 { " then " } else { ", " });
        }
        match *it {
            Item::Gap(a, b) => {
                p.s("unlabelled ").t(a, b);
            }
            Item::Name(name, k) => {
                p.compressed(name, k);
            }
        }
    }
    if items.is_empty() {
        p.s("nothing labelled");
    }
    if !empties.is_empty() {
        p.s(" (");
        for (j, (name, k)) in compress(&empties).into_iter().enumerate() {
            if j > 0 {
                p.s(", ");
            }
            p.compressed(name, k);
        }
        p.s(" matched nothing)");
    }
}

/// The explanation sentences for one example (docs/interface.md, 5).
#[must_use]
pub fn explain(example: &Example, tree: &AttemptTree, ctx: ExplainCtx<'_>) -> Vec<Sentence> {
    let cps: Vec<char> = example.input.chars().collect();
    let len = cps.len() as u64;
    let mut out = Vec::new();
    let mut p = Parts::new(&cps);
    let mut say = |rule, level, parts, from, to, span, node| {
        out.push(Sentence { rule, level, parts, from, to, span, node });
    };
    if example.status == Status::Ok {
        let value = example.value.clone().unwrap_or_default();
        let cut = ctx.limit.is_some_and(|l| crate::verdict::is_cut(&value, Some(l)));
        if example.consumed == len {
            p.s(format!("The parser succeeded on the whole input ({len} code points) and returned "))
                .c(&value)
                .s(if cut { " (cut to the run's limit)." } else { "." });
            say("S1", 0, p.take(), 0, len, None, None);
        } else {
            p.s(format!("The parser succeeded but stopped at {}, leaving ", example.consumed))
                .t(example.consumed, len)
                .s(" unread. If the whole input should match, end the parser with ")
                .c("<* eof")
                .s(". It returned ")
                .c(&value)
                .s(".");
            say("S1", 0, p.take(), example.consumed, len, None, None);
        }
        if example.truncated {
            p.s("The trace hit its cap, so some spans may be missing (outer ones go first); the result above is complete.");
            say("S6", 0, p.take(), 0, 0, None, None);
        }
        let nodes = span_node(example, tree);
        // In document order, each span before the spans inside it.
        let index = SpanIndex::new(&example.spans);
        let depths = index.depths();
        for (id, s) in example.spans.iter().enumerate() {
            let level = depths[id] + 1;
            let n = nodes.get(&id).copied();
            if s.start == s.end {
                p.l(&s.name).s(format!(" succeeded at {} without consuming input", s.start));
            } else {
                p.l(&s.name).s(" matched ").t(s.start, s.end).s(format!(" ({})", range_text(s.start, s.end)));
            }
            if let Some(n) = n {
                let (failed, rewound) = tried_before(tree, n);
                if !failed.is_empty() {
                    p.s(", after ").labels(&failed).s(" failed without consuming");
                }
                if !rewound.is_empty() {
                    p.s(if failed.is_empty() { ", after " } else { " and " })
                        .labels(&rewound)
                        .s(if rewound.len() > 1 { " were" } else { " was" })
                        .s(" rewound by ")
                        .c("try");
                }
            }
            let kids: Vec<&Span> = index.children(id).map(|c| &example.spans[c]).collect();
            if kids.is_empty() {
                p.s(".");
            } else if kids.len() == 1 && kids[0].start == s.start && kids[0].end == s.end {
                p.s(": all of it as ").l(&kids[0].name).s(".");
            } else {
                p.s(": ");
                contents(s, &kids, &mut p);
                p.s(".");
            }
            let parts = p.take();
            if s.start < s.end || level == 1 {
                let rule = if s.start == s.end { "S5" } else { "S2" };
                say(rule, level, parts, s.start, s.end, Some(id), n);
            }
        }
        return out;
    }
    // ---- exceptions ----
    if example.status == Status::Exception {
        p.s("The parser threw an exception: ").c(example.exception.as_deref().unwrap_or("")).s(".");
        say("X1", 0, p.take(), 0, len, None, None);
        if !example.attempts.is_empty() {
            p.s("The trace was kept: the exception came after the parse, while its result was shown.");
            say("X2", 0, p.take(), 0, 0, None, None);
        }
        return out;
    }
    // ---- failures ----
    let Some(e) = &example.error else { return out };
    let off = e.offset;
    let at_off = (off, (off + 1).min(len));
    // F1 summary
    p.s(format!("The parser failed at {off} (line {}, column {})", e.line, e.column));
    if !e.unexpected.is_empty() {
        p.s(": unexpected ").codes(&e.unexpected, " and ");
    }
    if !e.expected.is_empty() {
        p.s(if e.unexpected.is_empty() { ": expected " } else { "; expected " }).codes(&e.expected, " or ");
    }
    if !e.messages.is_empty() {
        p.s(if e.unexpected.is_empty() && e.expected.is_empty() { ": " } else { "; " })
            .codes(&e.messages, "; ");
    }
    p.s(".");
    say("F1", 0, p.take(), at_off.0, at_off.1, None, None);
    // F2 what matched first
    let before: Vec<&Node> = tree.nodes[ROOT]
        .children
        .iter()
        .map(|&c| &tree.nodes[c])
        .filter(|c| {
            c.kind == NodeKind::Label
                && c.outcome == Some(Outcome::Ok)
                && c.end.is_some_and(|end| end > c.at && end <= off)
        })
        .collect();
    if let (Some(first), Some(last)) = (before.first(), before.last()) {
        p.s("Before that, ");
        for (j, b) in before.iter().enumerate() {
            if j > 0 {
                p.s(if j == before.len() - 1 { " and " } else { ", " });
            }
            p.l(&b.label).s(" matched ").t(b.at, b.end.unwrap_or(b.at));
        }
        p.s(".");
        say("F2", 1, p.take(), first.at, last.end.unwrap_or(last.at), None, None);
    }
    // F3 the failure chain
    let chain = failure_chain(example, tree);
    if let (Some(&first), Some(&last)) = (chain.first(), chain.last()) {
        p.s("The failure is inside ");
        for (j, &c) in chain.iter().enumerate() {
            if j > 0 {
                p.s(" \u{203a} ");
            }
            p.l(&tree.nodes[c].label).s(format!(" (from {})", tree.nodes[c].at));
        }
        p.s(if chain.len() > 1 {
            ": each of these had consumed input, so none could step back and let an alternative run."
        } else {
            ": it had consumed input, so it could not step back and let an alternative run."
        });
        say("F3", 1, p.take(), tree.nodes[first].at, off, None, None);
        let ln = &tree.nodes[last];
        let ok_kids: Vec<&Node> = ln
            .children
            .iter()
            .map(|&c| &tree.nodes[c])
            .filter(|c| {
                c.kind == NodeKind::Label
                    && c.outcome == Some(Outcome::Ok)
                    && c.end.is_some_and(|end| end > c.at)
            })
            .collect();
        if let (Some(k0), Some(kn)) = (ok_kids.first(), ok_kids.last()) {
            let (from, to) = (k0.at, kn.end.unwrap_or(kn.at));
            let labels: Vec<&str> = ok_kids.iter().map(|c| c.label.as_str()).collect();
            p.s("Inside ")
                .l(&ln.label)
                .s(", ")
                .labels(&labels)
                .s(" matched ")
                .t(from, to)
                .s(" before the failure.");
            say("F3", 2, p.take(), from, to, None, None);
        }
    }
    // F4 what was tried at the offset
    let alts = alternatives_at(example, tree, off);
    if alts.count > 0 {
        p.s(format!("At {off} it tried "));
        // The top-level alternatives, each with the labels directly inside it.
        let mut flat: Vec<(&Alternative, usize, Vec<&str>)> = Vec::new();
        for g in &alts.groups {
            for (i, a) in g.alts.iter().enumerate() {
                if a.depth > 0 || a.reason == Reason::LoopEnd {
                    continue;
                }
                let inner: Vec<&str> = g.inner(i).map(|x| x.label.as_str()).collect();
                match flat.last_mut() {
                    Some((prev, k, prev_inner))
                        if prev.label == a.label
                            && prev.outcome == a.outcome
                            && inner.is_empty()
                            && prev_inner.is_empty() =>
                    {
                        *k += 1;
                    }
                    _ => flat.push((a, 1, inner)),
                }
            }
        }
        for (j, (a, k, inner)) in flat.iter().enumerate() {
            if j > 0 {
                p.s(if j == flat.len() - 1 { " and " } else { ", " });
            }
            p.l(&a.label)
                .s(if *k > 1 { format!(" \u{d7}{k} (") } else { " (".to_string() })
                .s(a.outcome.words());
            if !inner.is_empty() {
                p.s(": it tried ").labels(inner);
            }
            p.s(")");
        }
        p.s(".");
    } else if example.truncated {
        p.s(format!(
            "The trace stops before the parse reached {off} (it hit its cap), so what was tried there is not recorded. Raise the cap to see it."
        ));
    } else {
        p.s(format!(
            "No labelled parser started at {off}: the error came from unlabelled code there (a token parser, "
        ))
        .c("fail")
        .s(" or ")
        .c("unexpected")
        .s("). Add ")
        .c("<?>")
        .s(" labels to see more.");
    }
    say("F4", 1, p.take(), at_off.0, at_off.1, None, None);
    // F5 rewinds
    for r in tree.nodes.iter().filter(|n| n.kind == NodeKind::Rewind && n.end == Some(off)) {
        let x = explain_marker(tree, r.id);
        p.c("try").s(format!(
            " at {}{}",
            r.at,
            if r.label.is_empty() { " at the top level" } else { " inside " }
        ));
        if !r.label.is_empty() {
            p.l(&r.label);
        }
        p.s(" rewound ");
        if let Some(f) = x.failed {
            p.l(&tree.nodes[f].label).s(" (it had failed after consuming input)");
        } else {
            p.s("a failure that had consumed input");
        }
        match x.next.map(|n| &tree.nodes[n]) {
            Some(nx) if nx.kind == NodeKind::Label => {
                p.s(", so ").l(&nx.label).s(" could be tried next.");
            }
            _ => {
                p.s(", so the enclosing parser failed without consuming.");
            }
        }
        say("F5", 1, p.take(), r.at, r.at.max(off), None, Some(r.id));
    }
    // F6 commits, F7 the hint
    let mut seen: HashSet<String> = HashSet::new();
    let mut hinted = false;
    for c in tree.nodes.iter().filter(|n| n.kind == NodeKind::Commit && n.end == Some(off)) {
        let x = explain_marker(tree, c.id);
        p.s(format!(
            "The choice at {}{}",
            c.at,
            if c.label.is_empty() { " at the top level" } else { " inside " }
        ));
        if !c.label.is_empty() {
            p.l(&c.label);
        }
        p.s(" did not try its other alternatives: ");
        let who = x
            .failed
            .map(|f| &tree.nodes[f])
            .filter(|f| f.kind == NodeKind::Label && f.outcome == Some(Outcome::FailConsumed));
        match who {
            Some(w) if w.at > c.at => {
                p.s("its first alternative consumed ")
                    .t(c.at, w.at)
                    .s(" and then ")
                    .l(&w.label)
                    .s(" failed after consuming input");
            }
            Some(w) => {
                p.l(&w.label).s(" failed after consuming ");
                match w.end {
                    Some(end) if end > w.at => p.t(w.at, end),
                    _ => p.s("input"),
                };
            }
            None => {
                p.s("its first alternative had consumed ");
                if off > c.at {
                    p.t(c.at, off);
                } else {
                    p.s("input");
                }
                p.s(" before failing");
            }
        }
        if let Some(lc) = x.last_consumer.map(|l| &tree.nodes[l])
            && who.is_none_or(|w| w.id != lc.id)
            && let Some(end) = lc.end
            && end > lc.at
        {
            p.s(" (the last thing it consumed: ").l(&lc.label).s(" ").t(lc.at, end).s(")");
        }
        p.s(".");
        if let (Some(runs), Some(w)) = (ctx.runs, who) {
            let skipped: Vec<String> = probably_skipped(runs, &c.label, &w.label)
                .into_iter()
                .filter(|l| !x.left.iter().any(|&s| tree.nodes[s].label == *l))
                .collect();
            if !skipped.is_empty() {
                let labels: Vec<&str> = skipped.iter().map(String::as_str).collect();
                p.s(" Elsewhere in this run it went on to ").labels(&labels).s(".");
            }
        }
        let parts = p.take();
        let key = format!("{}@{}", who.map_or("", |w| w.label.as_str()), c.at);
        if !seen.insert(key) {
            continue;
        }
        say("F6", 1, parts, c.at, c.at.max(off), None, Some(c.id));
        if let Some(w) = who
            && !hinted
        {
            hinted = true;
            p.s("If the next alternative should get a turn when ")
                .l(&w.label)
                .s(" fails, wrap that parser in ")
                .c("try")
                .s(".");
            say("F7", 2, p.take(), w.at, w.at.max(off), None, Some(c.id));
        }
    }
    if example.truncated {
        p.s("The trace hit its cap: events after it are missing, so these sentences may be incomplete. The error itself is complete.");
        say("S6", 0, p.take(), 0, 0, None, None);
    }
    out
}

// ------------------------------------------------------------- debugger

/// The step card's sentence for event `i` (docs/interface.md, 2.4). The
/// card adds the cap note on the last event of a truncated log itself.
#[must_use]
pub fn step_sentence(example: &Example, i: usize) -> Vec<Part> {
    let cps: Vec<char> = example.input.chars().collect();
    let a = &example.attempts[i];
    let mut p = Parts::new(&cps);
    if a.token {
        p.s("Token ");
    }
    let label = if a.label.is_empty() { "(top level)" } else { a.label.as_str() };
    let end = a.end.unwrap_or(a.at);
    match a.ev {
        Event::Enter => {
            p.s("Trying ").l(label).s(format!(" at {}.", a.at));
        }
        Event::Ok if end > a.at => {
            p.l(label).s(" matched ").t(a.at, end).s(format!(" ({}).", range_text(a.at, end)));
        }
        Event::Ok => {
            p.l(label).s(format!(" succeeded at {} without consuming input.", a.at));
        }
        Event::FailEmpty => {
            p.l(label).s(format!(" failed at {} without consuming input", a.at));
            if end != a.at {
                p.s(format!(" (the error is reported at {end})"));
            }
            p.s(". The enclosing choice may try another alternative.");
        }
        Event::FailConsumed => {
            p.l(label).s(" failed after consuming input");
            if end > a.at {
                p.s(" ").t(a.at, end);
            }
            p.s(". No alternative can run unless a ").c("try").s(" rewinds it.");
        }
        Event::Rewind => {
            p.c("try").s(format!(" went back to {}", a.at));
            if !a.label.is_empty() {
                p.s(" inside ").l(&a.label);
            }
            p.s(format!(": the failure at {end} now counts as empty, so the next alternative may run."));
        }
        Event::Commit => {
            p.s("The choice");
            if !a.label.is_empty() {
                p.s(" inside ").l(&a.label);
            }
            p.s(format!(
                " started at {} will not try its other alternatives: its first one failed after consuming input (error at {end}).",
                a.at
            ));
        }
    }
    p.take()
}

/// The glyph and word of a timeline row's outcome tag.
#[must_use]
pub fn outcome_tag(ev: Event, open: bool) -> (&'static str, &'static str) {
    match ev {
        Event::Enter if open => ("\u{2026}", "no outcome"),
        Event::Enter => ("\u{25b8}", "enter"),
        Event::Ok => ("\u{2713}", "ok"),
        Event::FailEmpty => ("\u{2717}", "failed, empty"),
        Event::FailConsumed => ("\u{2717}", "failed, consumed"),
        Event::Rewind => ("\u{21ba}", "rewind"),
        Event::Commit => ("\u{2192}|", "commit"),
    }
}

/// A timeline row's summary (docs/interface.md, 2.3).
#[must_use]
pub fn row_summary(example: &Example, tree: &AttemptTree, cps: &[char], i: usize) -> String {
    let a = &example.attempts[i];
    let end = a.end.unwrap_or(a.at);
    match a.ev {
        Event::Enter if tree.nodes[tree.of_event[i]].outcome == Some(Outcome::Open) => {
            "no outcome recorded (the log hit its cap)".to_string()
        }
        Event::Ok if end > a.at => quote(cps, a.at, end),
        Event::Ok => "matched nothing".to_string(),
        Event::FailConsumed if end > a.at => format!("after {}", quote(cps, a.at, end)),
        Event::FailEmpty if end > a.at => format!("error at {end}"),
        Event::Rewind => format!("try went back to {}", a.at),
        Event::Commit => "no other alternative tried".to_string(),
        _ => String::new(),
    }
}

/// The event's range as text: `at N` or `from–to`.
#[must_use]
pub fn event_range(a: &Attempt) -> String {
    match a.ev {
        Event::Enter => range_text(a.at, a.at),
        _ => range_text(a.at, a.end.unwrap_or(a.at)),
    }
}

/// The status of an event's tone, for `data-status` on badges.
#[must_use]
pub fn tone_status(ev: Event) -> Option<&'static str> {
    match ev {
        Event::Ok => Some("ok"),
        Event::FailEmpty | Event::FailConsumed => Some("fail"),
        Event::Commit => Some("warn"),
        Event::Rewind => Some("running"),
        Event::Enter => None,
    }
}

/// The colour token of an event's tone, for underlines.
#[must_use]
pub fn tone_token(ev: Event) -> &'static str {
    match ev {
        Event::Ok => "--p101-ok-line",
        Event::FailConsumed | Event::FailEmpty => "--p101-fail-line",
        Event::Rewind => "--p101-running-line",
        Event::Commit => "--p101-warn-line",
        Event::Enter => "--p101-accent",
    }
}

/// Which marks the test string shows besides the spans.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overlay {
    /// The debugger is showing this step.
    pub debug_step: Option<usize>,
    /// A hovered code-point range from any view.
    pub hovered_range: Option<(u64, u64)>,
    /// Draw the error underline (any view but the debugger).
    pub error: bool,
}

/// The marks for the test string besides the spans, UTF-16: the error
/// caret and underline, the debugger's cursor, progress and subject ranges,
/// and a hovered range. Colours come from tokens through inline `style`, so no new CSS is
/// needed. Pair with [`overlay_caret`].
#[must_use]
pub fn overlay_marks(example: &Example, tree: Option<&AttemptTree>, overlay: &Overlay) -> Vec<Mark> {
    let conv = Utf16::new(&example.input);
    let len = example.input.chars().count() as u64;
    let mut out = Vec::new();
    if overlay.error
        && let Some(e) = &example.error
    {
        if e.offset < len {
            out.push(
                Mark::new(conv.at(e.offset), conv.at(len), "p101-error-rest")
                    .attr("title", format!("error at {}", e.offset)),
            );
        }
        out.extend(cursor_mark(&conv, len, e.offset, "--p101-error-mark", "p101-error-cursor"));
    }
    if let (Some(i), Some(tree)) = (overlay.debug_step, tree)
        && i < example.attempts.len()
    {
        let v = step_view(tree, &example.attempts, i);
        if let Some((from, to)) = v.progress
            && to > from
        {
            out.push(
                Mark::new(conv.at(from), conv.at(to), "p101-debug-progress")
                    .attr("style", "background: var(--p101-accent-soft)"),
            );
        }
        let s = v.subject;
        if !matches!(s.tone, Event::Enter | Event::FailEmpty) && s.to > s.from {
            out.push(Mark::new(conv.at(s.from), conv.at(s.to), "p101-debug-subject").attr(
                "style",
                format!(
                    "text-decoration: underline 2px var({}); text-underline-offset: 3px; text-decoration-skip-ink: none",
                    tone_token(s.tone)
                ),
            ));
        }
        out.extend(cursor_mark(&conv, len, v.pos, "--p101-accent", "p101-debug-cursor"));
    }
    if let Some((from, to)) = overlay.hovered_range
        && to > from
    {
        out.push(
            Mark::new(conv.at(from), conv.at(to), "p101-hover-range")
                .attr("style", "outline: 1px dashed var(--p101-span-hover-ring); outline-offset: 1px"),
        );
    }
    out
}

/// A bar before the character at `pos`, in the colour `token`: the
/// `p101-error-at` caret recoloured, or at the end of the input a bar after
/// the last character. Nothing for an empty input (use [`overlay_caret`]).
fn cursor_mark(conv: &Utf16, len: u64, pos: u64, token: &str, class: &str) -> Option<Mark> {
    let title = format!("offset {pos}");
    if pos < len {
        Some(
            Mark::new(conv.at(pos), conv.at(pos + 1), format!("p101-error-at {class}"))
                .attr("style", format!("--p101-error-mark: var({token}); --p101-span-border: var({token})"))
                .attr("title", title),
        )
    } else if len > 0 {
        Some(
            Mark::new(conv.at(len - 1), conv.at(len), format!("{class} is-end"))
                .attr("style", format!("box-shadow: inset -2px 0 0 var({token})"))
                .attr("title", title),
        )
    } else {
        None
    }
}

/// The test string's caret marker, UTF-16: the debugger cursor at the step,
/// else the error offset (when `overlay.error`).
#[must_use]
pub fn overlay_caret(example: &Example, tree: Option<&AttemptTree>, overlay: &Overlay) -> Option<usize> {
    if let (Some(i), Some(tree)) = (overlay.debug_step, tree)
        && i < example.attempts.len()
    {
        return Some(cp_to_utf16(&example.input, step_view(tree, &example.attempts, i).pos));
    }
    if overlay.error {
        return example.error.as_ref().map(|e| error_caret(&example.input, e));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;
    use trace_contract::TraceDoc;

    #[test]
    fn counts_utf16_units() {
        assert_eq!(cp_to_utf16("abc", 2), 2);
        // An emoji is one code point and two UTF-16 units.
        assert_eq!(cp_to_utf16("a😀b", 2), 3);
        // Arabic letters are one unit each.
        assert_eq!(cp_to_utf16("بسم", 2), 2);
        assert_eq!(cp_to_utf16("ab", 10), 2);
        let t = Utf16::new("a😀b");
        assert_eq!((t.at(0), t.at(1), t.at(2), t.at(3), t.at(9)), (0, 1, 3, 4, 4));
    }

    #[test]
    fn unshow_decodes_escapes() {
        assert_eq!(unshow("'\\128578'"), "'🙂'");
        assert_eq!(unshow("\"a\\1575\\&1\""), "\"a\u{627}1\"");
        assert_eq!(unshow("value"), "value");
    }

    #[test]
    fn depth_attr_cycles() {
        assert_eq!((depth_attr(1), depth_attr(8), depth_attr(9)), (1, 8, 1));
    }

    fn golden(name: &str) -> TraceDoc {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../parsec-traced/golden/{name}.json"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn show_alt(t: &AttemptTree, a: &Alternative, ind: &str, out: &mut String) {
        let label = |v: Option<NodeId>, word: &str| {
            v.map(|v| format!(" {word} {}", t.nodes[v].label)).unwrap_or_default()
        };
        let _ = writeln!(
            out,
            "{ind}alt {} {} {}{}{}",
            a.label,
            a.outcome.word(),
            a.reason.word(),
            label(a.via, "via"),
            label(a.by, "by")
        );
    }

    /// The lines `ui/design/phase4/check.cjs` prints, for one file.
    fn check_lines(file: &str, doc: &TraceDoc, out: &mut String) {
        let trees: Vec<AttemptTree> = doc.examples.iter().map(|e| attempt_tree(&e.attempts)).collect();
        let runs = choice_runs(&trees);
        // The sentences take them one tree at a time: the same runs.
        assert_eq!(run_choice_runs(doc.examples.iter().map(|e| &e.attempts[..])), runs, "{file}");
        for (i, (e, t)) in doc.examples.iter().zip(&trees).enumerate() {
            assert_eq!(t.of_event.len(), e.attempts.len());
            for k in 0..e.attempts.len() {
                let _ = step_view(t, &e.attempts, k);
                let _ = step_sentence(e, k);
            }
            let _ = writeln!(
                out,
                "\n=== {file}#{i} {} {} events={} nodes={} unmapped=0 spans={} mapped={} open={}{}",
                serde_json::to_string(&e.input).unwrap(),
                status_word(e.status),
                e.attempts.len(),
                t.nodes.len() - 1,
                flatten_spans(&e.spans).len(),
                span_node(e, t).len(),
                t.open_count(),
                if e.truncated { " truncated" } else { "" }
            );
            if let Some(err) = &e.error {
                for g in &alternatives_at(e, t, err.offset).groups {
                    let name =
                        if g.parent == ROOT { "(top level)" } else { t.nodes[g.parent].label.as_str() };
                    let _ = writeln!(out, "  group {name}");
                    for a in &g.alts {
                        show_alt(t, a, &"  ".repeat(a.depth + 2), out);
                    }
                }
            }
            for s in explain(e, t, ExplainCtx { runs: Some(&runs), limit: Some(200) }) {
                let _ = writeln!(out, "{}{} {}", "  ".repeat(s.level), s.rule, flat_text(&s.parts));
            }
        }
    }

    #[test]
    fn matches_explain_reference() {
        let mut out = String::new();
        for name in ["capped", "choice", "date", "expr", "ints", "json", "unicode"] {
            check_lines(&format!("{name}.json"), &golden(name), &mut out);
        }
        let reference = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("design/phase4/explain-reference.txt"),
        )
        .unwrap();
        if out != reference {
            if let Ok(path) = std::env::var("P101_DERIVE_OUT") {
                let _ = std::fs::write(path, &out);
            }
            let (a, b): (Vec<&str>, Vec<&str>) = (out.lines().collect(), reference.lines().collect());
            let mut shown = 0;
            for k in 0..a.len().max(b.len()) {
                let (x, y) = (a.get(k).copied().unwrap_or("<none>"), b.get(k).copied().unwrap_or("<none>"));
                if x != y {
                    eprintln!("line {}:\n  rust: {x}\n  ref:  {y}", k + 1);
                    shown += 1;
                    if shown > 20 {
                        break;
                    }
                }
            }
            panic!("derive output differs from explain-reference.txt ({} vs {} lines)", a.len(), b.len());
        }
    }

    #[test]
    fn an_exception_is_explained_with_its_text() {
        let doc = golden("throws");
        let said = |i: usize| -> Vec<(&'static str, String)> {
            let e = &doc.examples[i];
            explain(e, &attempt_tree(&e.attempts), ExplainCtx { runs: None, limit: None })
                .into_iter()
                .map(|s| {
                    let words = s.parts.iter().map(|p| match p {
                        Part::Str(w) | Part::Label(w) | Part::Code(w) => w.as_str(),
                        Part::Text { quoted, .. } => quoted.as_str(),
                    });
                    (s.rule, words.collect())
                })
                .collect()
        };
        assert_eq!(status_word(doc.examples[1].status), "exception");
        // Thrown in the parse: the text, and nothing about a trace.
        assert_eq!(said(1), vec![("X1", "The parser threw an exception: bang.".to_string())]);
        // Thrown in show: the trace was kept.
        let kept = said(2);
        assert_eq!(kept.iter().map(|s| s.0).collect::<Vec<_>>(), ["X1", "X2"]);
        assert!(kept[0].1.ends_with("lazy."), "{kept:?}");
        // The others are as without the throws.
        assert_eq!(said(0)[0].0, "S1");
    }

    #[test]
    fn error_step_on_json3() {
        let doc = golden("json");
        // docs/interface.md, 3.8: json#3 lands on step 119 (index 118).
        assert_eq!(error_step(&doc.examples[3]), Some(118));
        assert_eq!(error_step(&doc.examples[0]), None);
    }

    /// The test binary's allocator, counting each thread's allocations.
    mod allocs {
        use std::alloc::{GlobalAlloc, Layout, System};
        use std::cell::Cell;

        struct Counting;
        thread_local!(static COUNT: Cell<usize> = const { Cell::new(0) });

        // SAFETY: System's, with a count beside it.
        unsafe impl GlobalAlloc for Counting {
            unsafe fn alloc(&self, l: Layout) -> *mut u8 {
                let _ = COUNT.try_with(|c| c.set(c.get() + 1));
                unsafe { System.alloc(l) }
            }
            unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
                unsafe { System.dealloc(p, l) }
            }
        }

        #[global_allocator]
        static A: Counting = Counting;

        /// This thread's allocations so far.
        pub fn count() -> usize {
            COUNT.with(Cell::get)
        }
    }

    #[test]
    fn a_span_mark_allocates_only_the_text_of_its_span() {
        // A long trace has tens of thousands of span marks, made at load.
        let spans: Vec<Span> = (0..1000u32)
            .map(|k| Span { name: format!("s{k}"), start: u64::from(k), end: u64::from(k) + 1, depth: 0 })
            .collect();
        let input = "x".repeat(1000);
        let conv = Utf16::new(&input);
        let flat = flatten_spans(&spans);
        let before = allocs::count();
        let marks: Vec<Mark> = flat.iter().map(|f| span_mark(&conv, f, "")).collect();
        let n = allocs::count() - before;
        // Each: its attribute list, its key, label and range; the class,
        // the depth and the attribute names are shared. Plus the Vec.
        assert!(n <= 4 * marks.len() + 1, "{n} allocations for {} marks", marks.len());
        assert_eq!((&*marks[7].class, &marks[7].attrs["data-label"][..]), ("p101-span", "s7"));
    }

    #[test]
    fn marks_skip_quiet_and_empty_spans() {
        let doc = golden("json");
        let e = &doc.examples[0];
        // The second top-level span (the first is quiet white space).
        let second = SpanIndex::new(&e.spans).roots().nth(1).unwrap();
        let marks = highlight_marks(&e.input, &e.spans, Some(second), None);
        assert!(marks.iter().all(|m| m.to > m.from));
        assert!(marks.iter().all(|m| m.attrs.get("data-label") != Some("white space")));
        assert!(marks[0].class.contains("is-selected"));
        assert_eq!(marks[0].attrs.get("data-depth"), Some("1"));
    }

    #[test]
    fn mark_keys_lead_back_to_their_spans() {
        // The test-string editor reads a hovered mark's `data-span` with
        // shell::parse_span and shell::lineage: each key must lead back to
        // the span the mark was drawn for.
        use crate::shell;
        for name in ["json", "expr", "unicode", "capped"] {
            for e in &golden(name).examples {
                for m in highlight_marks(&e.input, &e.spans, None, None) {
                    let id = shell::parse_span(&m.attrs["data-span"]).expect(name);
                    let lineage = shell::lineage(&e.spans, id).expect(name);
                    let (_, s) = lineage.last().expect(name);
                    assert_eq!(m.attrs["data-label"], s.name, "{name}");
                    assert_eq!(m.attrs["data-range"], format!("{}\u{2013}{}", s.start, s.end), "{name}");
                }
            }
        }
    }

    #[test]
    fn deep_spans_stop_nesting_marks_at_the_cap_unless_picked() {
        let n: usize = 5000;
        let spans: Vec<Span> = (0..n)
            .map(|d| Span { name: format!("s{d}"), start: 0, end: 9, depth: u32::try_from(d).unwrap() })
            .collect();
        let keys = |selected, hovered| -> Vec<String> {
            highlight_marks("123456789", &spans, selected, hovered)
                .iter()
                .map(|m| m.attrs["data-span"].to_string())
                .collect()
        };
        let capped: Vec<String> = (0..MARK_DEPTH_CAP).map(crate::shell::span_key).collect();
        assert_eq!(keys(None, None), capped);
        let mut picked = capped.clone();
        picked.extend([crate::shell::span_key(100), crate::shell::span_key(n - 1)]);
        assert_eq!(keys(Some(n - 1), Some(100)), picked);
    }

    /// What the editor drew from one list of marks: CodeMirror sorted them
    /// by `from`, stably.
    fn drawn(mut marks: Vec<Mark>) -> Vec<Mark> {
        marks.sort_by_key(|m| m.from);
        marks
    }

    #[test]
    fn span_layers_add_up_to_the_one_list() {
        use crate::bridge::marks::combine;
        let check = |name: &str, input: &str, spans: &[Span], overlay: &[Mark]| {
            let layers = SpanMarks::new(input, spans);
            let mut picks: Vec<Option<SpanId>> = vec![None];
            let step = (spans.len() / 40).max(1);
            picks.extend((0..spans.len()).step_by(step).map(Some));
            picks.push(spans.len().checked_sub(1));
            for &selected in &picks {
                for &hovered in [None, selected, picks[picks.len() / 2], picks[picks.len() - 1]].iter() {
                    let picked = layers.picked(selected, hovered);
                    // The hover and the selection change two marks at most.
                    assert!(picked.len() <= 2, "{name}");
                    let mut top = picked;
                    top.extend_from_slice(overlay);
                    let mut one = highlight_marks(input, spans, selected, hovered);
                    one.extend_from_slice(overlay);
                    assert_eq!(combine(layers.base(), &top), drawn(one), "{name} {selected:?} {hovered:?}");
                }
            }
        };
        for name in ["json", "expr", "unicode", "capped", "throws"] {
            for e in &golden(name).examples {
                let t = attempt_tree(&e.attempts);
                let k = e.attempts.len() / 2;
                let o = Overlay { debug_step: Some(k), hovered_range: Some((0, 1)), error: true };
                check(name, &e.input, &e.spans, &[]);
                check(name, &e.input, &e.spans, &overlay_marks(e, Some(&t), &o));
            }
        }
        // Past the depth cap, where only picked spans are drawn.
        let deep: Vec<Span> = (0..200)
            .map(|d| Span {
                name: format!("s{d}"),
                start: u64::try_from(d / 70).unwrap(),
                end: 9,
                depth: u32::try_from(d).unwrap(),
            })
            .collect();
        check("deep", "123456789", &deep, &[Mark::new(0, 9, "p101-hover-range")]);
    }

    #[test]
    fn quiet_and_empty_spans_draw_nothing_nor_count_for_depth() {
        let span = |n: &str, start, end, depth| Span { name: n.into(), start, end, depth };
        // value [white space, space [number], eof]
        let spans = vec![
            span("value", 0, 9, 0),
            span("white space", 0, 1, 1),
            span("space", 1, 9, 1),
            span("number", 2, 4, 2),
            span("eof", 9, 9, 1),
        ];
        let got: Vec<_> = highlight_marks("123456789", &spans, None, None)
            .iter()
            .map(|m| {
                (
                    m.attrs["data-span"].to_string(),
                    m.attrs["data-label"].to_string(),
                    m.attrs["data-depth"].to_string(),
                )
            })
            .collect();
        let want = |k: &str, l: &str, d: &str| (k.to_string(), l.to_string(), d.to_string());
        assert_eq!(got, vec![want("0", "value", "1"), want("3", "number", "2")]);
    }

    #[test]
    fn tree_rows_skip_hidden_spans_and_collapse_hides_descendants() {
        let span = |n: &str, start, end, depth| Span { name: n.into(), start, end, depth };
        // a [space [b [c]], d], space [e]: `space` is quiet, so b and d sit
        // under a, and e, whose parent is hidden and top level, is a root.
        let spans = vec![
            span("a", 0, 9, 0),
            span("space", 0, 5, 1),
            span("b", 1, 4, 2),
            span("c", 2, 3, 3),
            span("d", 6, 8, 1),
            span("space", 9, 12, 0),
            span("e", 10, 11, 1),
        ];
        let flat = flatten_spans(&spans);
        let rows = tree_rows(&spans, &flat);
        let got: Vec<_> = rows.iter().map(|r| (r.id, r.parent, r.level, r.has_kids)).collect();
        assert_eq!(
            got,
            vec![
                (0, None, 0, true),
                (2, Some(0), 1, true),
                (3, Some(1), 2, false),
                (4, Some(0), 1, false),
                (6, None, 0, false)
            ]
        );
        assert_eq!(hidden_rows(&rows, &HashSet::new()), vec![false; 5]);
        assert_eq!(hidden_rows(&rows, &HashSet::from([2])), vec![false, false, true, false, false]);
        assert_eq!(hidden_rows(&rows, &HashSet::from([0])), vec![false, true, true, true, false]);
    }

    #[test]
    fn tree_rows_take_a_hundred_thousand_nested_spans() {
        let n = 100_000;
        let spans: Vec<Span> =
            (0..n).map(|d| Span { name: "x".into(), start: d, end: 2 * n - d, depth: d as u32 }).collect();
        let flat = flatten_spans(&spans);
        let rows = tree_rows(&spans, &flat);
        assert_eq!(rows.len(), n as usize);
        assert_eq!(rows.last().unwrap().level, n as usize - 1);
        assert!(hidden_rows(&rows, &HashSet::from([0]))[1..].iter().all(|&h| h));
    }

    #[test]
    fn overlay_converts_to_utf16() {
        let doc = golden("unicode");
        for e in &doc.examples {
            let t = attempt_tree(&e.attempts);
            let len16 = e.input.encode_utf16().count();
            for k in 0..e.attempts.len() {
                let o = Overlay { debug_step: Some(k), hovered_range: None, error: false };
                for m in overlay_marks(e, Some(&t), &o) {
                    assert!(m.from < m.to && m.to <= len16);
                }
                assert!(overlay_caret(e, Some(&t), &o).is_some_and(|c| c <= len16));
            }
        }
    }
}
