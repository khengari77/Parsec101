# UI contract

What the modules of the UI share: the state, who may write it, the offsets, the share link and the class names. The code comments refer to the sections here.

## Stack

- Leptos, client-side rendering, built with trunk (see `ui/README.md`).
- CodeMirror 6 through `ui/js/codemirror.js` and `ui/src/bridge/codemirror.rs`.
- The worker through `crates/worker-client` (`web::Client`).
- Trace types from `crates/trace-contract`, used directly: never re-declare them.

## State (`ui/src/state.rs`)

One `AppState`, provided through Leptos context (`use_context::<AppState>()`). All of its fields are signals:

- `source: RwSignal<String>`: the Haskell module.
- `examples: RwSignal<Vec<ExampleInput>>`. `ExampleInput { id: u32, text: String, expect: Expect }`, where `Expect` is `None`, `Parses`, `Fails` or `Shows(String)`. The `Expect` part is for the unit tests.
- `selected_example: RwSignal<u32>`: the id of the selected example.
- `options: RwSignal<Options>`, with `limit`, `cap` and `tokens`, passed to `RunOptions`.
- `run: RwSignal<RunState>`, which is one of:
  - `Idle`;
  - `Booting { progress }`;
  - `Compiling`, then `Running`;
  - `Done(Result)`, where `Result` is `Trace(Arc<TraceDoc>)` (the same `Arc` as `last_trace`), `Compile(Vec<Diagnostic>)`, `Runtime(String)`, `Rejected(Vec<Diagnostic>)`, `TimedOut`, `Crashed(String)`, `Broken(String)`, `Internal(String)` or `Cancelled`.
  - `run` also carries `timings` and the run id.
- `last_trace: RwSignal<Option<Arc<TraceDoc>>>`: the last good trace, decoded once (`trace::decode`) and shared, never cloned. Panels keep showing it while a new run is under way, dimmed.
- `trace_run: RwSignal<TraceRun>`: what `last_trace` was run on: the tabs' ids in the trace's order, and the run's value limit and event cap. Set with `last_trace`, just before it.
- `selected_span: RwSignal<Option<SpanId>>`, where `SpanId` is a `usize`: the span's index in the example's `spans`, a flat list in document order (`trace_contract::SpanIndex` gives parents and children).
- `hovered_span: RwSignal<Option<SpanId>>`.
- `debug_step: RwSignal<Option<usize>>`: an index into `attempts`.
- `hovered_range: RwSignal<Option<(usize, usize, Option<NodeId>)>>`: a code-point range, plus the attempt-tree node it came from. Any view can set it, and every view shows it.
- `stale: RwSignal<bool>`: `last_trace` is for an older state of the editors, so panels dim it.
- `problem: RwSignal<Option<RunResult>>`: the error on screen, kept while the next run is in flight.
- `mode: RwSignal<Mode>`: `Match`, `Debugger` or `UnitTests`.
- `theme: RwSignal<Theme>`: `Light`, `Dark` or `System`.

Panels read and write only these signals and never call each other. Only the runtime (`runtime.rs`) writes `run`, `last_trace`, `trace_run`, `stale` and `problem`, as the result of running; the fixture loader sets a trace too.

## Data flow

1. A change to `source`, `examples` or `options` triggers the runtime's debounced run. The waits come from `crates/edit-timing`: a code edit waits longer than an example edit.
2. The runtime builds a `worker_client::Request` with every example's text and sets `run`. On `Answer::Done { outcome: Run { json } }`, it decodes the JSON once into an `Arc<TraceDoc>` and sets `last_trace` and `run` to it.
3. Each panel derives its view from `last_trace` and the example selected in `selected_example`. The trace's `examples[i]` belongs to the tab whose id is `trace_run.ids[i]` (`shell::entry_for`), not to the tab now at position `i`: a tab added or removed since the run has moved the others. An entry for other text than its tab's is shown only while the trace is stale, dimmed.

## Offsets

- The trace counts in **code points**. CodeMirror counts in UTF-16 units.
- Convert only in `derive.rs` (`cp_to_utf16(text, cp) -> usize`) or in the JS bridge. Never anywhere else.
- Tests include emoji and Arabic.

## Derived data (`ui/src/derive.rs`)

- `flatten_spans(&[Span]) -> Vec<FlatSpan { id, name, start, end, depth, shown, shown_depth }>`, in document order.
- `tree_rows(&[Span], &[FlatSpan]) -> Vec<TreeRow>` and `hidden_rows`: the span tree's rows (shown spans only, each under its nearest shown ancestor) and which a collapse hides. The tree is one flat list with `aria-level`, built by a loop.
- `highlight_marks(input, spans, selected, hovered) -> Vec<Mark { from, to, class, title }>`, in UTF-16.
  - The class is `p101-span` plus `data-depth`, where top-level spans have depth 1 and `data-depth = ((depth - 1) mod 8) + 1`, from 1 to 8. The text, the tree swatch and the breadcrumb swatch all use this one mapping. Add `is-selected` or `is-hovered` when they apply.
  - Marks nest at most `MARK_DEPTH_CAP` (32) shown levels deep, because CodeMirror recurses once per level and thousands overflow the JS stack. The selected and hovered spans are drawn at any depth.
- `error_caret(input, &ParseError) -> usize`, in UTF-16.
- `summary(&Example) -> StatusLine { status, spans, attempts, consumed }`.
- For the debugger, the error view and the explanation: `attempt_tree`, `step_view`, `span_node`, `failure_chain`, `alternatives_at` (each alternative carries a `reason`: reported, via, loop-end, replaced, superseded or dropped), `explain` and `error_step`.
  - The spec is `docs/interface.md`.
  - The reference implementation is the `<script id="derive">` block in `ui/design/phase4/index.html`.
  - `ui/design/phase4/explain-reference.txt` is the expected output for `derive.rs`'s test; `node ui/design/phase4/check.cjs` regenerates it.
- Always use `error.offset` for the error position, never an event's `end` (gap G7 in `docs/interface.md`).
- A unit test whose value was cut off at the limit counts as unknown, not as a failure.

## Permalink (`ui/src/permalink.rs`)

- The URL fragment holds compressed JSON, base64url-encoded: `{ v: 1, src, ex, opt }`.
- Each entry of `ex` is one of `[text]`, `[text, "p"]` (should parse), `[text, "f"]` (should fail) or `[text, "s", value]` (should show the value).
- `opt` holds `{ limit, cap, tokens }`; fields left out take their defaults.

## Styling

- Use only the tokens and classes from `ui/style/theme.css` and `ui/style/base.css`. `ui/design/DESIGN.md` names them all, and `ui/design/prototype.html` (serve the repo root, open `/ui/design/prototype.html`) shows how they look together.
- No inline colours.

## Fixtures

- `?fixture=<name>` loads `parsec-traced/golden/<name>.json` into `last_trace`, together with that grammar's source and examples.
- The names are `json`, `date`, `expr`, `ints`, `choice`, `capped`, `unicode` and `throws`.
- The worker isn't booted in this mode. Every panel must work in it.

## Look

Nothing visual is copied from regex101: colours, fonts, icons, logo, CSS or wording. Its structure is followed.
