# Edit timing

When an edit in the playground starts a run, and what stays on screen meanwhile. Phase 0 put MicroHs in the fallback zone (`docs/phase0-results.md`): a code edit takes 1.2 to 1.6 s median to a result, a test-string edit 0.34 to 0.65 s. This design keeps the page close to live without a Run button for everyday edits, and without errors appearing while the user is still typing.

Code: `crates/parse-check` (the syntax check), `crates/edit-timing` (the scheduler), and an early `compiled` message in the spike worker (`spike/web/`). The Leptos UI doesn't exist yet, so both crates are standalone and tested on their own. Wiring them into the UI is issue #14.

## The rules

| After the user stops typing… | Wait | Why |
| --- | --- | --- |
| A test-string edit, module unchanged since it last compiled | 200 ms | Nothing recompiles, so a run is fast; a short wait keeps it feeling live |
| A code edit, and the module parses | 300 ms | Likely a finished thought; start compiling soon |
| A code edit, and the module doesn't parse | 1.5 s, then run anyway | Probably mid-edit, so don't show an error yet. Running after the wait means MicroHs's own error appears, and a wrong parse check can never block a run |
| A code edit before the parse check has loaded | 700 ms | A middle value until tree-sitter answers |
| Run button (or Ctrl-Enter) | none | Runs the current state at once, even if it already ran |

Every value is in `Timing` and can change at run time (`Scheduler::set_timing`), so the UI can offer them as settings.

**How I read "300 and 1.5 seconds for compiling".** As the two code-edit waits above: 300 ms when the module parses, 1.5 s when it doesn't. The other reading, a 300 ms wait plus a 1.5 s budget for the compile, would set a limit we don't control: MicroHs takes what it takes, and the worker client's 5 s timeout is already the cap. If you meant something else, only the defaults in `Timing::default()` change.

Other rules:

- **One run at a time.** Edits made during a run wait for it; then the newest state runs once. The busy worker is not killed for being superseded. This changes the build plan's "kill the busy worker" rule: Phase 0 measured a replacement worker at 0.85 to 0.97 s for its first compile, plus a 0.6 s boot and about 448 MB for the new spare, so waiting out a run of about 1.2 s is cheaper. Only the timeout kills a worker.
- **Nothing runs twice.** A state that already ran isn't run again unless the user presses Run. Undoing back to the last state run cancels the pending run.
- **Stale, not blank.** The last results stay on screen, dimmed, until newer results replace them. Results from a superseded run are still shown (dimmed), since they are newer than what was there. An error from a superseded run is held back, so errors never appear for code the user has already changed; it appears only if the user undoes back to that code, which won't run again by itself.
- **After a crash or timeout** the replacement worker has nothing compiled, so the next run compiles and uses the code-edit wait. A crash isn't retried automatically.

## Does the code type-check?

Two separate signals, and the UI should label them as such:

- **Parses** comes from tree-sitter-haskell, on every keystroke, in well under a millisecond after the first check. It only knows syntax. `many1 dig` parses fine and still won't compile.
- **Type-checks** comes from MicroHs, because nothing cheaper can answer it. I found no check-only mode in the MicroHs REPL that would be cheaper: `:type` goes through the same compile path. But compiling the module, which includes type checking, is the fast part of a run (0.36 to 0.47 s in Phase 0). The slow part is what comes after. So the worker now sends `{ type: 'compiled', runId, ok }` as soon as compiling ends, and the UI can show "type-checks" or "type error" 0.8 s or more before the results arrive. The scheduler tracks this as `View::type_check` (`Unknown`, `Checking`, `Ok`, `Failed`) and remembers recent verdicts, so an undo shows the old verdict at once.

## The parse check

`parse-check` wraps tree-sitter 0.27 and tree-sitter-haskell 0.24.1 (both MIT). It returns `Clean` or `Errors` with up to 16 locations, which the editor can later use for squiggles. It reparses incrementally: it finds the edit by comparing the old and new text, so the caller just passes the new text.

It builds for `wasm32-unknown-unknown`, the Leptos target, with no JavaScript imports (`crates/parse-check/build-wasm.sh`). Measured in Node 22 (same V8 as Chrome) on the cloud VM from Phase 0:

| | |
| --- | --- |
| Size | 3.95 MB raw, 347 KB gzip, 230 KB brotli (adds about 9% to the 2.44 MB download) |
| Compile and instantiate | 11 ms |
| First check of a module | 2 to 6 ms |
| Check after a one-character edit, median | 0.28 ms (date, 22 lines) to 1.05 ms (143 lines) |

Natively it is 2 to 4 times faster. To keep the first result on load as fast as before, the UI should load the parse check after the worker, and use the 700 ms wait until it has.

False alarms matter more than misses: a false alarm costs the user the 1.5 s wait, a miss only an early compile error. Every Haskell module in the repo checks clean, as does a module written to cover common styles (`tests/corpus/Styles.hs`: operators, records, guards, comments and strings holding brackets, Arabic and emoji). tree-sitter-haskell may still reject some GHC extensions; the cost is the long wait, never a blocked run.

## Tests

Run with `cargo test --release`. `P101_QC_SCALE` multiplies every case count, `P101_QC_SEED` replays a seed (the tests print theirs), and `QUICKCHECK_TESTS` sets a fixed count; see `docs/ci.md`.

**Scheduler (`crates/edit-timing/tests/`).** 21 fixed scenarios for the rules above, and a QuickCheck simulation: each case is a random session (random waits or the defaults, edits and undos at typing speed and with long breaks, late parse-check answers, Run presses) against a simulated worker with random compile and run times and random outcomes, including compile errors, timeouts and crashes. The simulation keeps its own record of what the editors hold, what the worker has compiled and what MicroHs said, and checks after every step that:

- at most one run is in flight, and every run is for what the editors hold;
- no run starts before its wait is over, and the idle worker never waits longer (the timer is set to exactly when the run is due);
- the predicted run kind matches what the worker will do;
- no state runs twice without a Run press;
- results never go back to an older run, stale flags are right, and no error appears for code the user had already left;
- the type-check status matches what MicroHs said about the current module;
- at the end the final state has run, its result is on screen, and it arrived no later than the last edit plus the longest wait plus two runs.

200,000 sessions pass (about 29 user events and 11 runs each). quickcheck caps every property at 10,000 cases unless `max_tests` is raised, so the first 200,000 run was really 10,000; the tests now raise the cap, and the 200,000 figure is from a rerun after that fix. Seven deliberate bugs planted in the scheduler (wrong wait, two runs at once, a stale flag never set, and others) were each caught. The simulation also found a real bug while I wrote this: an error held back for code the user had left disappeared for good if they undid back to that code. It is fixed and has its own scenario test.

**Parse check (`crates/parse-check/tests/`).** The corpus and plainly broken snippets, plus QuickCheck properties: after random edit sequences (brackets, layout, keywords, comment openers, Arabic, emoji) the incremental check agrees with a fresh parse on whether the module is clean, and on clean code builds the identical tree; deleting a stretch of a module and typing it back ends on the identical clean tree; removing any closing bracket that is real syntax, or inserting an opening one before any token, is caught; any random text gets the same answer twice; reported locations lie inside the text; and the computed edit rebuilds the new text exactly. About 10,000 cases pass. QuickCheck also showed that on badly broken code the incremental and fresh parses can mark different error spans (both still say "errors"), because tree-sitter's error recovery depends on what it reuses. So the spans are hints for the editor only, and the scheduler uses just clean or not.

**Worker message (`spike/web/`).** `spike/web/test/session-compiled.test.cjs` checks the early `compiled` callback against a fake REPL: sent before the harness runs, `false` on a compile error, not sent when only the test strings changed; `spike/web/client.test.cjs` checks that the worker client hands it to the run that asked, before that run's result. Neither has been run against the real wasm build in this branch.

## Using it from the UI

```rust
let mut s = Scheduler::new(Timing::default(), snapshot, SyntaxHint::Unknown);
// On every editor change: hash the text, check the module, report the edit.
s.edit(now, Edit::Source { key: hash(&src), syntax: hint(checker.check(&src)) });
// After every event, and when the timer from next_wakeup() fires:
if let Some(run) = s.poll(now) { client.run(run.id, &src, &examples) }
set_timer(s.next_wakeup());
// From the worker client:
s.compiled(run_id, ok);
s.finished(run_id, Outcome::Ran);
// Draw from s.view(): results (dimmed if stale), problem, running, pending,
// type_check, syntax.
```

## Later

Making code edits themselves faster is a separate track. Two thirds of a code edit is the MicroHs REPL rebuilding its type-checking state after the module compiles. Issue #15 records the measurement that decides between a small MicroHs patch and a fork with per-binding incremental type checking, which could also go upstream. If that lands, these waits can shrink; the scheduler doesn't need to change.
