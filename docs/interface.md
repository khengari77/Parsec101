# Interface: Phase 4 analysis views

Owner: agent G (Phase 4 design). Prototype: `ui/design/phase4/index.html`, reference output: `ui/design/phase4/explain-reference.txt`.

This document specifies the analysis views in the right-hand area: Match, Debugger, Error, Explanation and Unit tests. It also covers how they link to the test string. Every view derives from trace v1 (`crates/trace-contract`) for the selected example and from nothing else: there is no static analysis of the Haskell source.

The workflow follows regex101's: a pattern on top, test strings below, an explanation, a match panel, a step debugger and unit tests. A regex101 user knows where to look. None of regex101's look, colours, icons or wording is reused. The layout, glyphs, words and colour roles here are our own.

The derivations are given as pseudo-code. Their reference implementation is the `<script id="derive">` block of the prototype, between `// ==== derive begin` and `// ==== derive end`; agent D ports it to `ui/src/derive.rs`. Function names below match the JS names, and the Rust names are their snake_case forms (`attempt_tree`, `alternatives_at`, `explain`, ...).

To run the prototype, serve the folder with `python3 -m http.server -d ui/design/phase4` and open `http://localhost:8000/`. Browsers block `fetch` from `file://`; the page says so and offers *Open trace…*. The URL hash takes `g` (golden), `ex` (example index), `tab`, `step` and `t` (tests), e.g. `#g=json&ex=3&tab=error`.

## 1. Shared derived data

All of this is computed once per example, when `last_trace` or `selected_example` changes, and memoised. Nothing here allocates per step.

### 1.1 The attempt tree (`attempt_tree`)

The trace's `attempts` is a flat event log. The views need it as a tree of *nodes*, where one node joins a label's `enter` and its close.

```text
Node { id, kind: Label | Token | Rewind | Commit, label, at, end: Option,
       depth, outcome: Ok | FailEmpty | FailConsumed | Open | (none for markers),
       enter: Option<event index>, close: Option<event index>,
       children: Vec<Node>, parent }

attempt_tree(attempts):
  root = Node{kind: Root, depth: -1}
  stack = [root]
  of_event = array of len(attempts)
  for (i, a) in attempts:
    if a.ev == enter:
      n = Label{label, at, depth, outcome: Open, enter: i}
      push n under top(stack); stack.push(n); of_event[i] = n
    else if a.ev in {ok, fail-empty, fail-consumed} and not a.token:
      pop while top.depth > a.depth               # malformed nesting: leave Open
      if top != root and top.depth == a.depth and top.label == a.label:
        top.outcome = a.ev; top.end = a.end; top.close = i; of_event[i] = top; pop
      else:                                       # orphan close, keep as a leaf
        leaf Label{outcome: a.ev, close: i, orphan: true} under top
    else:                                         # token event, rewind, commit
      leaf {kind: Token if a.token else a.ev, outcome: a.ev if token} under top
  return {root, nodes (in creation order), of_event}
```

Invariants, which the reference harness checks on every golden: every event maps to exactly one node (`unmapped=0`), and labels left unclosed occur only in truncated examples.

Helpers:

- `consumed(n)` is `n.outcome == FailConsumed || (n.outcome == Ok && n.end > n.at)`. A `fail-consumed` counts as consumed even when `end == at`, because a failed `string` reports its error at the string's start.
- `ancestors(n)` lists the label nodes around `n`, outermost first, without the root.

### 1.2 Span to node (`span_node`)

A span is a label that succeeded on the final path, so it has an `ok` event. The mapping goes from a span (`SpanId`, its index in the example's flat `spans`) to the **last** `ok` label node with the same `(name, start, end, depth)`, where depth is the span's depth in the span tree. In a truncated example the depth is ignored, because outer spans were dropped. The reverse map, node to span, comes from the same pass.

All 37 non-truncated golden examples map every span. The truncated `capped` examples map only the spans whose events fell under the cap; an unmapped span simply has no timeline link.

### 1.3 Positions and quoting

- Every offset in the trace is in code points. Views index `cps = input.chars()`. Conversion to UTF-16 for CodeMirror happens only in `derive.rs` (`cp_to_utf16`), as the UI contract says.
- `quote(cps, from, to, max = 28)` produces a Haskell-style string literal of the slice: `\n`, `\t`, `\r`, `\"`, `\\`, `\NNN` for other controls. Longer slices keep the head and tail around `…`. Sentences and timeline rows use it, never raw input, so control characters and RTL text cannot break the line.
- `range_text(from, to)` is `"at N"` for an empty range and `"from–to"` otherwise.
- Token labels from parsec come through Haskell `show`, e.g. `'\128578'`. The error view shows them decoded (`unshow`: inside a `'…'` or `"…"` literal, replace `\NNN` with the code point) and keeps the raw text in a tooltip.
- Labels are user text, so they may be RTL or contain U+FFFD. Always render them inside `<bdi>`.

### 1.4 Signals

These signals exist in `ui/CONTRACT.md`: `selected_example`, `last_trace`, `selected_span`, `hovered_span`, `debug_step: Option<usize>` (an index into `attempts`) and `mode`.

Proposed additions (none of them changes the worker protocol):

| Signal | Type | Used by |
| --- | --- | --- |
| `hovered_range` | `Option<(usize, usize, Option<NodeId>)>` | Test string highlight from any view: timeline row, alternative, sentence (section 6). `hovered_span` stays for span-tree hover. |
| `debug_collapsed` | `HashSet<NodeId>` | Folded labels in the timeline. Reset when the example changes. |
| `debug_filter` | `String` | Label substring filter. |
| `muted_labels` | `HashSet<String>` | Labels hidden in the timeline and in deep explanation sentences. Kept per session; could go in the permalink later. |
| `show_token_events` | `bool` | Timeline token rows. The default is on when the run had `tokens: true`. |
| `examples[i].expect` | `None \| Parses \| Fails \| Shows(String)` | Already in `ExampleInput`; section 4 defines its semantics and permalink form. |

## 2. Debugger

### 2.1 Purpose

The debugger replays one parse step by step: what was tried, where, what it matched, where it backtracked and why it stopped. It answers "what did my parser actually do on this input?".

### 2.2 Layout

The tab has five parts, top to bottom:

1. **Toolbar**: first, previous, play/pause, next, last; then *over*, *out*, *next backtrack*, *error*; a speed select, a scrubber and the position `k / N`.
2. **Step card**: one sentence describing the current event (2.4), and the open-label breadcrumbs (`Open: value › object › member`), each a button that jumps to that label's `enter`, followed by `cursor at P`.
3. **Filter bar**: label filter, token events toggle, collapse all and expand all, and chips for hidden labels with an × to show them again.
4. **Timeline**: an indented list, one row per visible step (2.3).
5. **Key strip**: a one-line reminder of the shortcuts.

The **test string** on the left shows the step while the debugger tab is active:

- The **cursor** is a vertical bar before the character at `pos`, or in the end-of-input slot, with the offset written above it.
- The **progress** range runs from the innermost open label's `at` to `pos`, in a light background.
- The **subject** range is underlined in the event's tone: green for ok, red for fail-consumed, purple for rewind, amber for commit. It is not drawn for enter and fail-empty, which have no extent.

The error caret and span shading stay underneath.

### 2.3 Rows and the step model

A row is one event of `attempts`, shown at `depth × indent` with vertical indent guides. Its content:

| Part | Content |
| --- | --- |
| Step number | Event index + 1. |
| Fold twisty | On `enter` rows of labels with children. |
| Outcome tag | Glyph and word, so colour is never the only signal: `▸ enter`, `✓ ok`, `✗ failed, empty`, `✗ failed, consumed`, `↺ rewind`, `→\| commit`, `… no outcome`. |
| Label | In `<bdi>`, `(top level)` when empty. Token rows use the monospace token text. |
| Range | `at N` or `from–to`. |
| Summary | ok: the quoted match or `matched nothing`; fail-consumed: `after "…"`; fail-empty with `end > at`: `error at E`; rewind: `try went back to N`; commit: `no other alternative tried`; enter of an Open label: `no outcome recorded (the log hit its cap)`; collapsed: `K events folded`. |
| Hide button | On label rows, shown on hover or focus. It adds the label to `muted_labels`. |

`debug_step` is always an event index. The visible rows are computed like this:

```text
visible_rows(example, tree):
  for each event i in order:
    n = of_event[i]
    skip if n is a token and !show_token_events
    if n.label in muted_labels and n is a label: skip i..=n.close; continue
    skip if any ancestor of n is muted
    if filter is set: keep only nodes whose label contains it (case-insensitive),
                      plus their ancestors as dimmed context rows
    if event i is the enter of a collapsed label n:
      emit Row{ step: n.close ?? i, drawn_at: i, collapsed: true }   # one row
      continue after n.close (or stop if n is Open)
    emit Row{ step: i }
```

Stepping moves through the visible rows, so a collapsed subtree counts as one step, showing the state after its close. If the current step is not visible (it was filtered out), "next" goes to the first visible row after it.

### 2.4 What a step shows (`step_view`)

```text
step_view(tree, attempts, i) -> {pos, subject{from,to,tone}, open[], progress}
  a = attempts[i]; n = of_event[i]
  pos   = enter: a.at | ok: a.end | fail-empty: a.at | fail-consumed: a.end
          | rewind: a.at | commit: a.end
  subject = (a.at, a.end ?? a.at, tone = a.ev)
  open  = ancestors(n) + [n] if a.ev == enter else ancestors(n)
  progress = (open.last.at, max(open.last.at, pos)) if open is non-empty
```

Step card sentences, with *L* for the label:

| Event | Sentence |
| --- | --- |
| enter | Trying *L* at A. |
| ok, `end > at` | *L* matched "…" (A–E). |
| ok, `end == at` | *L* succeeded at A without consuming input. |
| fail-empty | *L* failed at A without consuming input [(the error is reported at E)]. The enclosing choice may try another alternative. |
| fail-consumed | *L* failed after consuming input ["…"]. No alternative can run unless a `try` rewinds it. |
| rewind | `try` went back to A [inside *L*]: the failure at E now counts as empty, so the next alternative may run. |
| commit | The choice [inside *L*] started at A will not try its other alternatives: its first one failed after consuming input (error at E). |

Token events get the prefix "Token". On the last event of a truncated log, the card adds "last recorded event (cap reached)".

### 2.5 Controls and keyboard

Keys work while the debugger panel (`tabindex=0`) or a control inside it has focus. Global shortcuts would fight CodeMirror. The filter input swallows its own keys: Esc clears it and returns focus to the panel, and Enter returns focus.

| Key | Button | Action |
| --- | --- | --- |
| → ↓ j | ▶ | Next visible row. |
| ← ↑ k | ◀ | Previous visible row. |
| Shift+→ | over | On an `enter`: jump to its close (skip the subtree). Otherwise: next. |
| Shift+← | | On a label's close: back to its `enter`. Otherwise: previous. |
| Shift+↑ | out | To the close of the label around the current node (the last row at top level). |
| Home / End | \|◀ ▶\| | First / last row. |
| Space | Play | Play/pause: one row per tick (slow 600 ms, normal 250 ms, fast 80 ms); stops at the end. Any other key stops it. |
| b / Shift+b | next backtrack | Next / previous `fail-consumed`, `rewind` or `commit` event that is visible. If there is none, the card says so. |
| e | error | Jump to `error_step` (3.8). Disabled when the parse succeeded. |
| Enter | twisty | Fold/unfold the label at the current step. |
| / | | Focus the filter. |
| Esc | | Clear the filter and the hidden labels. |
| (click) | | A row: select that step. A test string character: the first `enter` at that offset, else the first event with `at ≥ offset`. |

The scrubber's range is `0..N-1`; dragging it selects the first visible row at or after that event.

The debugger opens at step 0 for a successful example and at `error_step` for a failed one. `debug_step` goes in the permalink.

### 2.6 Filter, hide, fold

- **Filter**: a substring of a label. Matching rows are shown in full and their ancestors' rows appear dimmed for context. The filter text is kept when the example changes.
- **Hide** (mute): removes a label and everything that ran inside it, e.g. `white space`, which is noise in most grammars. The same set drops level ≥ 2 explanation sentences that mention the label.
- **Fold**: the twisty on an `enter` row, Enter on the current step, or *collapse all* (which folds every label at depth ≥ 1 that has children). Jumping to a node from another view (the error view, the explanation, the span tree) unfolds its ancestors and clears the filter and any hide that covers it.

### 2.7 Commit and rewind markers

Rewind and commit are rows of their own, in the tone colours, at the depth of the content inside their label. Their summary names what happened; the full reason is given by `explain_marker` (3.6) in the error view. *Next backtrack* visits them in order. In the test string, the subject range of a rewind spans from where the `try` started to the error position, so the user sees what was given back.

### 2.8 Truncated traces

When `truncated` is true, `attempts` holds only the first N events, where N is the cap.

- The timeline ends with a dashed banner: **The log stops at its cap (N events).** It adds that nothing after this point was recorded, that K labels are still open and show no outcome, that the result and the error are complete, and that raising the trace cap in the run options shows the rest.
- The `enter` rows of Open labels say "no outcome recorded".
- The example list badge shows `ok*` or `fail*`.
- `error_step` falls back to the last event.

### 2.9 Debugger states

| State | Display |
| --- | --- |
| No run yet / loading | Toolbar disabled; "Run the parser to record a trace." / a spinner row. |
| Compile error | "The parser did not compile; nothing to step through." with a link to the error in the editor. |
| `attempts` empty | "No events were recorded." The parser ran but entered no labels and the token events were off; suggest turning them on in the run options. |
| Stale (source or input edited since the run) | Rows dimmed, "Showing the last run" note; stepping still works on the old trace. |
| Truncated | Section 2.8. |

### 2.10 Debugger accessibility

- The timeline is `role=tree` with `role=treeitem` rows, `aria-level` = depth + 1 and `aria-expanded` on foldable rows. The current row has `aria-selected=true` and is scrolled into view with `block: nearest`.
- Each row has an `aria-label`: "step 12: failed after consuming input xz at 1".
- The step card is `aria-live=polite`, set to `off` while playing, so a screen reader is not flooded.
- The outcome tags carry words, not only colour. Glyphs are decorative.
- `prefers-reduced-motion` disables smooth scrolling.

### 2.11 Size

The trace cap defaults to 2000 events (`Trace.Run`). Up to that, a plain list is fine; the prototype renders all rows. Above about 2000 rows, use a virtualised list with a fixed row height (`--p101-row-height`, 24 px), keeping `visible_rows` as the model.

## 3. Error view

### 3.1 Purpose

The error view shows where and why the parse failed: the furthest position, what parsec expected, which alternatives ran there, and why some alternatives never got a turn. It also suggests the usual fix (`try`).

### 3.2 Layout

From top to bottom:

1. Heading **Failed at offset O**, `line L, column C`, and a *Show in the debugger* button that jumps to `error_step`.
2. **The line with a caret**: the input line containing O, with its line number. The character at O is boxed in the error colour with a bar before it. When O is at the end of the line or input, a labelled slot reads `end of line` / `end of input`. Characters after O are muted. It uses `dir=auto`, so Arabic reads correctly; the box sits on the character, so there is no monospace `^` alignment to break with emoji or RTL.
3. **Unexpected** and **Expected** chips (and **Messages** when present) from `error.unexpected`, `error.expected` and `error.messages`, with tokens decoded (1.3).
4. **Parsec's message**: `error.rendered` verbatim in a `<pre>`.
5. **Where it failed**: the failure chain (3.4) as breadcrumb buttons `value 0–12 › object 0–12 › … › array 6–12`, with the line "Each of these labels had consumed input when the error happened, so none of them could step back" (singular form for one).
6. **Tried at offset O**: the alternatives table (3.5).
7. **Why other alternatives did or did not run**: one box per F5/F6 sentence (section 5) with the rewind or commit tag, a *show this step* link, and the F7 hint as "Fix? …" under the box it belongs to.

The test string shows the error offset with a wavy underline while any tab other than the debugger is active.

### 3.3 Trace fields used

`error.{offset,line,column,unexpected,expected,messages,rendered}`, `attempts` (through the tree), `truncated`, and the input.

The furthest offset is always `error.offset`, never the maximum `end` of the events. They can differ: e.g. `fail-empty 'end of input' 5 6` while `error.offset` is 5, because parsec merges errors.

### 3.4 Failure chain (`failure_chain`)

```text
failure_chain(example, tree):
  off = error.offset; chain = []; level = root
  loop:
    next = last child c of level with c.kind == Label, c.outcome == FailConsumed, c.end == off
    if none: break
    chain.push(next); level = next
  return chain          # outermost first
```

An empty chain means nothing had consumed input at the failure: every alternative failed empty at O. The view then says so instead of showing breadcrumbs.

### 3.5 Alternatives tried at the offset (`alternatives_at`)

```text
alternatives_at(example, tree, off) -> {offset, groups: [{parent, alts}], count}
  pick(n) = n is a Label, n.at == off, and (n failed, or n.outcome == Ok and n.end == n.at)
  visit the tree in order; a picked node inside another picked node goes into
  that one's `inner` list instead of the top level
  group the top-level picks by their parent node, in order of appearance
  for each pick n:
    reason =
      reported    if n.label in error.expected
      via         else if a descendant label/token at `off` is in expected (alt.via = it)
      loop-end    else if n.parent is a Label with outcome Ok
      replaced    else if an ancestor label at `off` is in expected (alt.by = nearest)
      superseded  else if some label/token with outcome FailConsumed and end == off
                  closes after n and is neither inside n nor around it
      dropped     otherwise
    outcome = "ok-empty" for Ok, else the failure kind
```

The table has the columns **Alternative**, **Outcome** and **In parsec's message?**. Inner alternatives are indented under their owner. Group header rows read "inside *L* (started at A, *outcome*)" or "at the top level". Rows whose reason is not reported or via are dimmed. Clicking a row opens its close step in the debugger; hovering it highlights its range.

Verdict wording:

| reason | Text |
| --- | --- |
| reported | yes |
| via | yes, as *X* inside it (a failure after consuming keeps the inner expectation) |
| loop-end | no: it only ended a loop or option inside a parser that succeeded |
| replaced | no: replaced by the label *L* around it |
| superseded | no: a later parser failed after consuming input here, and parsec keeps only that error |
| dropped | no: parsec merged it away |

For example, in choice#7 (`#xq`), `ab` and `ac` are superseded, `xy` is superseded (its `try` rewound it, but `xz` then consumed), and `xz` is via `"xz"`. In json#3, `space` is a loop-end (parsec omits loop-ending failures inside parsers that succeeded, such as `space` inside `white space`), and `number`, `string`, `array` and `object` are replaced by `value`.

### 3.6 Why a choice stopped or went on (`explain_marker`)

```text
explain_marker(m):            # m is a Rewind or Commit node
  sibs = m.parent.children; k = index of m
  left = the run of siblings before k, walking backwards, that started at or
         after m.at (skip inner markers with at >= m.at; stop at an earlier one
         or at a sibling with at < m.at)
  last_consumer = last of left with consumed(x)
  failed        = last of left that failed
  next          = first non-marker sibling after k
  return {left, last_consumer, failed, next}
```

- **Rewind**: the body of the `try` is `left`, `failed` is the failure it turned into an empty one, and `next` is the alternative that then got its turn.
- **Commit**: the left side of the `<|>` consumed and failed, so the right side never ran. The trace does not name the right side (gap G1), so the view never invents it. The optional "probably skipped" hint comes from `choice_runs`:

  ```text
  choice_runs(all trees of the run):
    for each node, over its label children in order:
      a run is a maximal sequence where each label but the last started at the same
      `at` as the next and failed empty, or failed consumed and was rewound
    key each run (sequence of labels, length >= 2) by the parent's label
  probably_skipped(runs, commit, culprit) =
    the labels after `culprit` in any run under commit.label, not already in `left`
  ```

  This produces "Elsewhere in this run it went on to *object*". It is a heuristic and is worded as one.

Only markers with `end == error.offset` are explained in the error view; other markers are explained only by the debugger rows.

### 3.7 Commit hint

After the innermost commit whose culprit is a label that failed after consuming, add once: "If the next alternative should get a turn when *L* fails, wrap that parser in `try`." It is phrased as a condition: sometimes the real fix is the input (json#3's trailing comma), and the hint must not claim otherwise. Later, a "Jump to source" link can search the editor for `<?> "L"` (gap G2).

### 3.8 Error step (`error_step`)

```text
error_step(example):
  walk back from the last event while ev is not ok/enter and end == error.offset
  return the earliest event so reached, or the last event if none
```

This lands on the last alternative that failed at the offset, before the failure bubbled out (json#3: step 119, `"{"` failed empty at 12).

### 3.9 Error view states

| State | Display |
| --- | --- |
| Example parsed | "No error. The parser succeeded on this test string." If `consumed < length`: "It stopped at C and left the rest unread; end the parser with `<* eof` if the whole input should match." |
| Example threw | "Exception. The parser threw on this test string; the other strings ran as usual." Then the exception's text. If the parse itself threw: "It threw during the parse, so its trace is lost too." The debugger says the same instead of "No events were recorded." |
| Truncated | The chips and the message are complete, because the error comes from the result, not the log. "Tried at offset" says "The trace stops before the parse got here (it hit its cap). Raise the cap to see what was tried." |
| No labelled alternative at O | "No labelled parser started here. Add `<?>` labels to see the alternatives." |
| No chain | "No label had consumed input when the error happened: every alternative failed empty at this offset." |
| Compile error / no run | As for the debugger (2.9). |

### 3.10 Error view accessibility

- The caret line has `aria-label="line L with the error position marked"`, and the caret character has `title="offset O"`.
- The chips are text.
- The table is a real `<table>` with headers, and its rows are focusable (`tabindex=0`); focusing a row highlights its range like hovering does.
- The why boxes are focusable and carry their tag word.

## 4. Unit tests

### 4.1 Purpose

The tests tab checks that every test string still does what it should, in the way regex101's unit tests do, but for parsers: parse, fail, or produce a given value.

### 4.2 Assertions and evaluation

`ExampleInput.expect` holds the assertion for each test string. All fields come from the tab's own entry in `last_trace` (found by its id, and only while its input is the tab's text).

| expect | Pass when | Otherwise shows |
| --- | --- | --- |
| `None` | (not a test) | — |
| `Parses` | `status == "ok"` | `failed at O` |
| `Fails` | `status == "fail"` | `it parsed` |
| `Shows(s)` | `status == "ok" && value == s` | `failed at O`, or "different value" with a diff |

An example of status `exception` fails every expectation, with "threw an exception". "Fill from current results" leaves its expectation as it was.

**Cut values**: the worker keeps the first `limit` code points of a longer `value` and appends `...` (default 200; 0 cuts nothing). When `value` ends with `...`, is longer than the limit of the run that made it (not the one set now), and `s` starts with `value` without the `...`, the verdict is **unknown**: "the value was cut at the run's limit (N); raise the limit". It is not a failure.

**Diff**: the first differing code point index k, then about 12 code points before k and 12 from k of each side, with the differing part marked:

```text
first difference at character 9
expected …JObject [ ]
actual   …JObject [("a",JNumber…
```

### 4.3 Layout

- A summary line: **k of n pass**, plus **m failing** in red when m > 0; buttons *Fill from current results* and *Clear*.
- A table with the columns #, test string (a button that selects it), expectation (select + value field for "should produce"), result (badge + value or failure offset) and verdict (✓ pass / ✗ fail / ? unknown, with the reason and the diff).
- The tab label shows `k/n` when any test is set.
- The test string list on the left shows ✓ ✗ ? per row.

*Fill from current results* snapshots the current results. A failure becomes `Fails`; a success becomes `Shows(value)`, or `Parses` if the value was cut. This is the quickest way to pin today's behaviour before editing the parser.

### 4.4 Mapping to the trace

Tests use only `status`, `value` and `error.offset`; they never need the attempt log. So they are correct even when the trace is truncated. They are re-evaluated whenever `last_trace` changes; no extra worker run is needed, because every test string is already an example of the run.

### 4.5 Permalink encoding (agent E, `permalink.rs`)

The proposed field is `ex`: an array with one entry per test string, in order.

```text
ex: [ [text] | [text, "p"] | [text, "f"] | [text, "s", value] ]
e.g. [["{\"a\": 1}","s","JObject [(\"a\",JNumber 1.0)]"],["{,}","f"],["[]","p"],["x"]]
```

It is short, and it is stable if more assertion kinds are added later (e.g. `"o", offset` for "fails at offset"). It is part of the JSON before compression, like the rest of the permalink state. The prototype stores it base64url in `#t=`.

### 4.6 Tests states

| State | Display |
| --- | --- |
| No tests | "No tests yet", plus the fill button. |
| Stale | Verdicts dimmed and "not re-run yet". |
| Compile error | All verdicts "not run". |
| Run in progress | The previous verdicts stay, dimmed. |

### 4.7 Tests accessibility

- The selects and inputs have labels ("expectation for test string 3").
- Verdicts carry words, not only colour.
- The tab badge has a `title` ("3 of 5 tests pass").

## 5. Explanation

### 5.1 Purpose

The explanation is plain-language sentences generated from the trace: what matched what and why it failed. It plays the role of regex101's explanation panel, but describes this parse rather than the pattern.

### 5.2 Sentence model

```text
Sentence { rule, level (0 = summary, 1.., indentation), parts, from, to,
           span?: SpanId, node?: NodeId }
Part = Str | Label(name) | Text{quoted, from, to} | Code(text)
```

Views style the parts: labels bold and underlined, quoted input in monospace chips, code in the code colour. They never parse the text. `from`/`to` give the range highlighted on hover. `span` selects a span on click; `node` opens the step in the debugger. The rule id is shown faintly at the right, for debugging and this spec.

`explain(example, tree, ctx{runs, limit})` returns the sentences in this order. The text below is the template; `«…»` marks parts, `[…]` an optional piece.

### 5.3 Success rules

**S1 summary** (level 0, range = whole input or the unread rest):

- If `consumed == len`: "The parser succeeded on the whole input (N code points) and returned «code value»[ (cut to the run's limit)]."
- Otherwise: "The parser succeeded but stopped at C, leaving «text C..len» unread. If the whole input should match, end the parser with «code <* eof». It returned «code value»."

**S6 truncated** (level 0, if `truncated`): "The trace hit its cap, so some spans may be missing (outer ones go first); the result above is complete."

**S2 per span**, depth first, level = span depth + 1; range = the span; span = the span:

```text
«label» matched «text s..e» (s–e)  [S3]  [contents]  .
```

**S3 history** (needs the span's node, 1.2): the siblings at the same `at` tried just before it (`tried_before`, walking back over markers and tokens). Fail-empty siblings give ", after «A» and «B» failed without consuming". Fail-consumed siblings (rewound) give "[and | , after] «C» was rewound by «code try»". Repeats are compressed as `«L» ×k`.

**S4 contents**:

- A span whose only child covers all of it: ": all of it as «child»".
- Otherwise ": " followed by the children and the unlabelled gaps between them, in order. Gaps read "unlabelled «text»". Consecutive equal names are compressed (`«digit» ×3`). The separators are ", " and " then " before the last item.
- Zero-width children are not listed in the sequence; they go in a note "(«x», «y» matched nothing)".
- No children and no gaps: "nothing labelled".

**S5 zero-width spans**: "«label» succeeded at N without consuming input" plus S3/S4. Only top-level zero-width spans get their own sentence; nested ones appear only in their parent's S4 note.

### 5.4 Failure rules

**F1 summary** (level 0, range = the offset's character): `The parser failed at O (line L, column C)[: unexpected «U1» and «U2»][; expected «E1», «E2» or «E3»][; «message»; …].`

**F2** (level 1, if any): the top-level labels that succeeded with `at < end ≤ O`: "Before that, «A» matched «text» and «B» matched «text»."

**F3 chain** (level 1, if the chain is non-empty): "The failure is inside «A» (from a) › «B» (from b) …: each of these had consumed input, so none could step back and let an alternative run." With one label it uses the singular. Then, at level 2, if the last chain node has ok children that consumed: "Inside «L», «x», «y» and «z» matched «text» before the failure."

**F4 tried** (level 1). It uses `alternatives_at`, without loop-end alternatives, and compresses consecutive equal (label, outcome) pairs into `×k`: "At O it tried «A» (failed without consuming), «B» ×2 (matched nothing) and «C» (failed without consuming: it tried «c1», «c2»)." There are two fallbacks:

- Truncated: "The trace stops before the parse reached O (it hit its cap), so what was tried there is not recorded. Raise the cap to see it."
- Otherwise: "No labelled parser started at O: the error came from unlabelled code there (a token parser, «code fail» or «code unexpected»). Add «code <?>» labels to see more."

**F5 rewinds** (level 1, for each rewind with `end == O`; node = the rewind): "«code try» at A [inside «L» | at the top level] rewound «failed» (it had failed after consuming input), so «next» could be tried next." If there is no next label: "…, so the enclosing parser failed without consuming."

**F6 commits** (level 1, for each commit with `end == O`, innermost first, deduplicated by culprit@at; node = the commit). Let *who* be `explain_marker(c).failed`, but only if it is a label with outcome fail-consumed.

- If *who* started at the commit's `at`: "The choice at A [inside «L» | at the top level] did not try its other alternatives: «who» failed after consuming «text who.at..who.end | input»."
- If *who* started later: "…: its first alternative consumed «text A..who.at» and then «who» failed after consuming input."
- If there is no *who*: "…: its first alternative had consumed «text A..O» before failing[ (the last thing it consumed: «label» «text»)]."
- Then, if `probably_skipped` is non-empty: " Elsewhere in this run it went on to «x» and «y»."

**F7 hint** (level 2, once per failure, after the first F6 that has a *who*): "If the next alternative should get a turn when «who» fails, wrap that parser in «code try»."

**S6 truncated** (level 0, last, if truncated): "The trace hit its cap: events after it are missing, so these sentences may be incomplete. The error itself is complete."

### 5.4a Exception rules

An example of status `exception` gets these instead of the success or failure rules.

**X1 summary** (level 0, range = the whole input): `The parser threw an exception: «code text».`

**X2 trace kept** (level 0, if `attempts` isn't empty): "The trace was kept: the exception came after the parse, while its result was shown."

### 5.5 Explanation layout and interactions

- The sentences form a list indented by level, and S1/F1 are bold.
- Hovering or focusing a sentence highlights its range in the test string and its node's rows in the timeline.
- Clicking a sentence selects its span (S2/S5) or opens its step in the debugger (F5/F6).
- Level ≥ 2 sentences that mention a muted label are hidden.
- Footer: "Generated from the trace…".

### 5.6 Explanation states

The explanation is empty only when there is no run ("Run the parser to see an explanation") or on a compile error ("The parser did not compile."). When stale, it is dimmed with "for the last run".

### 5.7 Explanation accessibility

The list is a plain `<ul>`, and the sentences are real text, so they read correctly. Rule ids are `aria-hidden`.

## 6. Linking the views

One rule: **hover previews, click commits**. Every element with a range carries it (`data-hover-from`/`data-hover-to` in the prototype, `hovered_range` in the app). An element backed by a node also carries the node id, so all views highlight the same node.

| Source | On hover | On click |
| --- | --- | --- |
| Test string character | `hovered_span` = innermost span at the offset (`span_at`; zero-width spans never win); its span row, its timeline rows (via `span_node`) and explanation sentences light up. | In the debugger: jump to the first `enter` at the offset. Elsewhere: `selected_span`. |
| Span tree row | `hovered_span`; test string range; timeline rows of its node. | `selected_span` (ring in the test string); a double click opens its close step in the debugger. |
| Timeline row | `hovered_range` = node range; span row if mapped. | `debug_step`. |
| Breadcrumb (step card, failure chain) | Range of that label. | Jump to its enter or close step. |
| Alternative row | Its range. | Debugger at its close step. |
| Why box / sentence | Its `from..to`; node rows. | Span selection or debugger step (5.5). |
| Example list / tests row | — | `selected_example`; derived data recomputed; step reset (0, or `error_step`). |

Precedence in the test string, bottom to top: span shading by depth (`data-depth` = depth % 6), error underline, debugger progress, debugger subject, selection ring, hover, cursor. Hover always wins so the user sees what they point at.

Jumping to a node from any view unfolds its ancestors, clears the filter and unhides the node's label, then switches to the debugger tab and scrolls the row into view.

## 7. MVP cut

Build in this order; each item is usable on its own.

**Must (demo)**

1. `attempt_tree`, `step_view`, `span_node`, `failure_chain`, `alternatives_at` (with `reason`), `error_step` in `derive.rs`. Diff against `ui/design/phase4/explain-reference.txt` via a Rust test that prints the same lines.
2. Debugger: the flat indented timeline (2.3) without folding; first/prev/next/last, play, scrubber, the arrow/Home/End/Space keys; the test string cursor, progress and subject; the step card with breadcrumbs; the truncated banner.
3. Error view: heading, caret line, chips, rendered message, failure chain, alternatives table with verdicts.
4. Explanation: S1, S2 (without S3 history), S5, S6, F1, F2, F3, F4, F6 without the "elsewhere" heuristic, F7.
5. Unit tests: Parses/Fails/Shows, the count in the tab, ✓/✗ in the list, fill from results; the permalink `ex` field.

**Should (if time)**

- Label filter, token toggle, hide labels; step over/out; b/e keys.
- F5 sentences; why boxes in the error view; S3 history; S4 gap text.
- Hover linking timeline ↔ test string ↔ span tree (the click linking is in Must).
- Decoding `show` escapes in the chips.

**Later**

- Folding and collapse all; virtualised timeline.
- `choice_runs` / "probably skipped".
- Jump to source by label search; muted labels in the permalink; "fails at offset" assertions.

## 8. Trace data gaps

These are things the views would like that trace v1 does not carry. None blocks the MVP; each is worked around above.

| # | Gap | Effect | Workaround now | Possible fix (trace v2) |
| --- | --- | --- | --- | --- |
| G1 | A commit does not name the right-hand alternatives it skipped. | We cannot say "`<\|> object` never ran". | `choice_runs` heuristic, worded as a guess. | Record a choice id at `<\|>`, or the label of the right side when known. |
| G2 | Labels have no source location. | No jump from a row to the `<?>` in the source. | Search the editor for `<?> "label"`. | `labelAt` with `HasCallStack` in the fork. |
| G3 | A failed `string` reports `end == at` even though it consumed. | The consumed text of a failed token is unknown. | `consumed()` trusts `fail-consumed`; the text is shown as "input". | Emit the furthest consumed offset separately from the error offset. |
| G4 | Spans do not reference their `ok` event. | Span to node mapping is by (name, start, end, depth), last match. | 1.2; exact on all non-truncated goldens. | Add the event index to each span. |
| G5 | After span truncation the depth is lost. | Mapping ignores depth when truncated, so it may pick the wrong node. | Accept; flagged by the truncation banner. | Keep the depth in spans, or drop inner spans first. |
| G6 | An unlabelled `fail`/`unexpected` leaves no event. | F4 cannot say where a message came from. | The "no labelled parser" fallback. | Emit an event for `parserFail`/`unexpected`. |
| G7 | `error.offset` can differ from every event `end` after error merging. | The furthest position cannot be recomputed from the log. | Always use `error.offset`. | None needed; document it in the contract. |
| G8 | Token labels are Haskell `show` output (`'\128578'`). | Unreadable non-ASCII in chips and rows. | `unshow` for display (1.3). | Emit the raw token next to the shown label. |
| G9 | The run's `limit` is not in the trace. | A cut value is detected by the `...` suffix plus the length. | Assume the run options in the UI state. | Put `limit` and `cap` in `TraceDoc`. |

## 9. Prototype and reference output

- `ui/design/phase4/index.html`: one self-contained page (inline CSS and JS, no build, no network). All styling uses `--p101-*` custom properties declared in two blocks at the top: light in `:root` and dark in `[data-theme=dark]`. Replace them with `ui/style/theme.css`. Class names follow the UI contract where one exists (`p101-panel`, `p101-tab`, `p101-badge`, `data-depth`).
- `ui/design/phase4/data/`: copies of the golden traces and their grammars: json, choice, unicode, capped, date, expr, ints.
- `ui/design/phase4/check.cjs`: runs the derive block over every golden. It checks the invariants (every event mapped, spans mapped, step views) and prints the alternatives with reasons and every explanation sentence. Run it with `node ui/design/phase4/check.cjs` from the repo root.
- `ui/design/phase4/explain-reference.txt`: its output, the expected text for the `derive.rs` port.
