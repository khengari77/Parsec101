# Edit timing

When an edit in the playground starts a run, and what stays on screen meanwhile. Phase 0 put MicroHs in the fallback zone (`docs/phase0-results.md`): a code edit takes 1.2 to 1.6 s median to a result, a test-string edit 0.34 to 0.65 s. This design keeps the page close to live without a Run button for everyday edits, and without errors appearing while the user is still typing.

Code: `crates/parse-check` (the syntax check), `crates/edit-timing` (the scheduler), and an early `compiled` message in the worker. In the UI, `ui/src/runtime.rs` drives the scheduler, `ui/src/parsecheck.rs` loads the parse check into the page, and `ui/src/syntax.rs` turns its answer into the scheduler's hint.

## The rules

| After the user stops typing… | Wait | Why |
| --- | --- | --- |
| A test-string edit, module unchanged since it last compiled | 200 ms | Nothing recompiles, so a run is fast; a short wait keeps it feeling live |
| A code edit, and the module parses | 300 ms | Likely a finished thought; start compiling soon |
| A code edit, and the module doesn't parse | 1.5 s, then run anyway | Probably mid-edit, so don't show an error yet. Running after the wait means MicroHs's own error appears, and a wrong parse check can never block a run |
| A code edit before the parse check has loaded, or on a site without it | 700 ms | A middle value until tree-sitter answers |
| Run button (or Ctrl-Enter) | none | Runs the state it was pressed on as soon as the worker is free, even if it already ran. An edit to a different state cancels the press, so that state waits its own pause |

Every value is in `Timing` and can change at run time (`Scheduler::set_timing`), so the UI can offer them as settings.

**How I read "300 and 1.5 seconds for compiling".** As the two code-edit waits above: 300 ms when the module parses, 1.5 s when it doesn't. The other reading, a 300 ms wait plus a 1.5 s budget for the compile, would set a limit we don't control: MicroHs takes what it takes, and the worker client's 5 s timeout is already the cap. If you meant something else, only the defaults in `Timing::default()` change.

Other rules:

- **One run at a time.** Edits made during a run wait for it; then the newest state runs once. The busy worker is not killed for being superseded. This changes the build plan's "kill the busy worker" rule: Phase 0 measured a replacement worker at 0.85 to 0.97 s for its first compile, plus a 0.6 s boot and about 448 MB for the new spare, so waiting out a run of about 1.2 s is cheaper. Only the timeout kills a worker. This rule is provisional: it is decided together with whether to keep a spare worker at all (issue #18), and only `Scheduler`'s handling of a busy worker would change.
- **The last state run isn't run again by itself.** Undoing back to it cancels the pending run. An older state can run again if the user returns to it, because only the last start is remembered.
- **A rejected module isn't recompiled for a test-string edit.** MicroHs's answer depends only on the module, so while the module is the one that last failed to compile, editing the test strings starts nothing and the compile error stays on screen. Pressing Run still compiles it again.
- **Stale, not blank.** The last results stay on screen, dimmed, until newer results replace them. Results from a superseded run are still shown (dimmed), since they are newer than what was there. An error from a superseded run is held back, so errors never appear for code the user has already changed; it appears only if the user undoes back to that code, which won't run again by itself. A compile error belongs to the module alone: it is current, and shown, whenever the module matches, whatever the test strings hold.
- **The parse check doesn't stop errors flashing by itself.** Many half-typed words still parse (69 to 92%, depending on the example, in a measurement from the first review of PR 16), so a half-typed name can still compile after 300 ms and fail. What keeps such an error off the screen is the rule above: if the user has typed on by the time it arrives, it is held back.
- **After a crash or timeout** the replacement worker has nothing compiled, so the next run compiles and uses the code-edit wait. A crash isn't retried automatically.

## Does the code type-check?

Two separate signals, and the UI should label them as such:

- **Parses** comes from tree-sitter-haskell, on every keystroke, in well under a millisecond after the first check. It only knows syntax. `many1 dig` parses fine and still won't compile.
- **Type-checks** comes from MicroHs, because nothing cheaper can answer it. I found no check-only mode in the MicroHs REPL that would be cheaper: `:type` goes through the same compile path. But compiling the module, which includes type checking, is the fast part of a run (0.36 to 0.47 s in Phase 0). The slow part is what comes after. So the worker now sends `{ type: 'compiled', runId, ok }` as soon as compiling ends, and the UI can show "type-checks" about 0.6 s before the results arrive. A type error gains nothing: a failed compile ends the run, so the message and the result arrive together. The scheduler tracks this as `View::type_check` (`Unknown`, `Checking`, `Ok`, `Failed`) and remembers recent verdicts, so an undo shows the old verdict at once.

## The parse check

`parse-check` wraps tree-sitter 0.27 and tree-sitter-haskell 0.24.1 (both MIT). It returns `Clean` or `Errors` with up to 16 locations, which the editor can later use for squiggles. Each location is given in UTF-8 bytes and in UTF-16 code units (what a browser editor counts); `utf16_offset` converts any other byte offset. The C ABI used for timing returns 2 for text that isn't UTF-8 and keeps its cached tree. It reparses incrementally: it finds the edit by comparing the old and new text, so the caller just passes the new text.

It builds for `wasm32-unknown-unknown`, the Leptos target, with no JavaScript imports (`crates/parse-check/build-wasm.sh`). Measured in Node 22 (same V8 as Chrome) on the cloud VM from Phase 0:

| | |
| --- | --- |
| Size | 3.95 MB raw, 330 KB gzip, 231 KB brotli (adds about 8% to the 3.0 MB brotli site) |
| Compile and instantiate | 11 ms |
| First check of a module | 2 to 6 ms |
| Check after a one-character edit, median | 0.28 ms (date, 22 lines) to 1.05 ms (143 lines) |

Natively it is 2 to 4 times faster.

### In the page

The parse check is its own wasm module, not linked into the app's. Linked in, its 231 KB brotli would add about 65% to the app's 355 KB wasm, which the page waits for before it draws anything, and every app build would need a C compiler for wasm32. On its own it costs the first load nothing:

- `ui/scripts/stage-build.sh` builds it with `build-wasm.sh` and serves it as `build/parse-check.<hash>.wasm`, a hash of its content, named by `<meta name="p101-parse-check">`. So a browser never pairs a page with a parse check cached from another deploy; `ci/check-asset-urls.cjs` checks this, as for the worker, the MicroHs build and the harness. Without a clang for wasm32 the site still builds, without the parse check, and code edits always wait 700 ms; the asset check refuses such a site, so CI and the deploy can't ship one.
- `ui/src/parsecheck.rs` fetches it after the worker's first answer, so it never competes with MicroHs's download and boot, and compiles it with `WebAssembly.compile` (Chrome refuses a synchronous compile of a module this size on the main thread). Until then, and for good if it fails to load or to answer, code edits wait 700 ms as before.
- `ui/src/syntax.rs` (`tell_source`) checks a module once, when it first changes, and gives the scheduler `Clean`, `Errors` or `Unknown`. An edit made before the check loaded keeps its 700 ms; if it loads before that run starts, the answer moves the run's due time to 300 ms or 1.5 s after the edit, not after the load.

False alarms matter more than misses: a false alarm costs the user the 1.5 s wait, a miss only an early compile error. A false alarm never skips a compile: the run still starts after 1.5 s, and MicroHs decides (`a_false_alarm_only_costs_the_longer_pause` in `ui/src/syntax.rs`). Every Haskell module in the repo checks clean (all 78 tracked `.hs` files, by `cargo run --release -p parse-check --example scan -- $(git ls-files '*.hs')`), and `tests/corpus.rs` keeps it so for every grammar the gallery ships, the harness and a module written to cover common styles (`tests/corpus/Styles.hs`: operators, records, guards, comments and strings holding brackets, Arabic and emoji). tree-sitter-haskell may still reject some GHC extensions; the cost is the long wait, never a blocked run. Two known false alarms in plain Haskell 2010, both pinned in `tests/corpus.rs` so a grammar update that fixes them shows up: a list comprehension with no space after the bar, `[x|x<-xs]`, and a character literal `'|'` inside a list, `['|', c]`.

## Tests

Run with `cargo test --release`. `P101_QC_SCALE` multiplies every case count, `P101_QC_SEED` replays a seed (the tests print theirs), and `QUICKCHECK_TESTS` sets a fixed count; see `docs/ci.md`.

**Scheduler (`crates/edit-timing/tests/`).** 27 fixed scenarios for the rules above, and a QuickCheck simulation: each case is a random session (random waits or the defaults, changed mid-session, edits and undos at typing speed and with long breaks, late parse-check answers, Run presses, reports for runs that aren't in flight) against a simulated worker with random compile and run times and outcomes, including timeouts and crashes. Whether a module compiles is fixed per module, as with MicroHs, and the simulated worker skips the compile on the same rule as `MhsSession`, so the simulation doesn't share the scheduler's idea of when a compile happens. It keeps its own record of what the editors hold, what the worker has compiled and what MicroHs said, and checks after every step that:

- at most one run is in flight, and every run is for what the editors hold;
- no run starts before its wait is over, and the idle worker never waits longer (the timer is set to exactly when the run is due);
- the predicted run kind matches what the worker will do;
- the last state run isn't started again without a Run press, and a module known to be rejected isn't recompiled for a test-string edit;
- results never go back to an older run, stale flags are right, and no error appears for code the user had already left;
- the type-check status matches what MicroHs said about the current module, and once nothing is running or due, a "type error" badge always has its compile error on screen;
- a report for a run that isn't in flight changes nothing;
- at the end the final state has run, its result is on screen, and it arrived no later than the last edit plus the longest wait plus two runs.

Each `cargo test` runs 20,000 sessions (about 29 user events and 11 runs each) and 5,000 edit bursts; CI's weekly deep run runs five times as many. quickcheck silently caps a property at 10,000 cases unless `max_tests` is raised, so the tests raise it with the case count. Each of the scheduler bugs found in review B of PR 16, put back one at a time (a Run press surviving an edit, a rejected module recompiled for a test-string edit, a compile error hidden by a test-string edit), fails the simulation. The simulation also found a real bug while I wrote this: an error held back for code the user had left disappeared for good if they undid back to that code. It is fixed and has its own scenario test.

**Parse check (`crates/parse-check/tests/`).** The corpus and plainly broken snippets, plus QuickCheck properties: after random edit sequences (brackets, layout, keywords, comment openers, Arabic, emoji) the incremental check agrees with a fresh parse on whether the module is clean, and on clean code builds the identical tree; deleting a stretch of a module and typing it back ends on the identical clean tree; removing any closing bracket that is real syntax, or inserting an opening one before any token, is caught; any random text gets the same answer twice; reported locations lie inside the text; and the computed edit rebuilds the new text exactly. 5,900 cases per `cargo test`, five times as many in the weekly deep run. QuickCheck also showed that on badly broken code the incremental and fresh parses can mark different error spans (both still say "errors"), because tree-sitter's error recovery depends on what it reuses. So the spans are hints for the editor only, and the scheduler uses just clean or not.

**Worker message (`spike/web/test/`).** `node --test spike/web/test/*.test.cjs`, run by CI with the other Node tests, checks the early `compiled` callback against a fake REPL: sent before the harness runs, `false` on a compile error, not sent when only the test strings changed; `spike/web/client.test.cjs` checks that the worker client hands it to the run that asked, before that run's result. Neither has been run against the real wasm build in this branch.

**In the UI (`ui/src/syntax.rs`).** Against the real parse check and scheduler: before the check loads a code edit waits 700 ms; one that parses runs after 300 ms; one that doesn't (the smoke test's `broken = = 1`) and the known false alarm `[x|x<-xs, even x]` both run after 1.5 s and still compile; every gallery grammar gets 300 ms; a check that loads late moves the pending run without restarting its pause; a module is checked once; and a test-string edit keeps its 200 ms when the module doesn't parse. Seven of the eight fail with the old wiring, which always said `Unknown` (the 700 ms one is the case that wiring kept). The smoke test (`ui/e2e/smoke.cjs`) checks the same in Chrome against the real worker: the syntax error's run starts no sooner than 1.2 s after the edit, and the undo's within 650 ms.

## Using it from the UI

This is what `ui/src/runtime.rs` and `ui/src/syntax.rs` do.

```rust
let mut s = Scheduler::new(Timing::default(), snapshot, SyntaxHint::Unknown);
// On every editor change: hash the text and report the edit, checking the
// module only when it changed (tell_source).
s.edit(now, Edit::Source { key: hash(&src), syntax: hint(parsecheck::parses(&src)) });
// When the parse check finishes loading, for an edit still waiting:
s.set_syntax(key, hint(parsecheck::parses(&src)));
// After every event, and when the timer from next_wakeup() fires:
// The scheduler's run id never goes to the worker: the worker client numbers
// its own runs. The glue's callbacks capture run.id, so no mapping is needed.
if let Some(run) = s.poll(now) {
    let id = run.id;
    client.run(&src, &examples,
        move |ok| s.compiled(id, ok),                 // early 'compiled' message
        move |result| s.finished(id, outcome(result))); // Ran, CompileError, …
}
set_timer(s.next_wakeup());
// Draw from s.view(): results (dimmed if stale), problem, running, pending,
// type_check, syntax.
```

## Later

Making code edits themselves faster is a separate track. About two thirds of a code edit comes after the module has compiled; where that time goes hasn't been measured yet. Issue #15 records the measurement that decides between a small MicroHs patch and a fork with per-binding incremental type checking, which could also go upstream. If that lands, these waits can shrink; the scheduler doesn't need to change.
