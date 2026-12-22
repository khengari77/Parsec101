//! The test strings: tabs, the selected one's editor with its spans, and
//! the unit tests (docs/interface.md, section 4). Owned by agent B.
//!
//! - Tabs add, remove and switch test strings; each shows the last run's
//!   ok/fail dot and, with an expectation, its verdict (✓, ✗ or ?).
//! - The editor draws the spans (nested, coloured by depth). Hovering one
//!   sets `hovered_span` and `hovered_range`; a click selects it
//!   (`selected_span`), and the crumbs under the editor show where it sits.
//!   Another view's `hovered_range` is drawn too.
//! - The bar above the editor holds the run's result for this string and
//!   its expectation; [`UnitTestsPanel`] lists them all.
//!
//! A result belongs to a tab only while the trace's input equals the tab's
//! text, so a removed or edited tab never shows another string's result.

use crate::bridge::codemirror::{CodeEditor, MarkEvent, Variant};
use crate::layout::Icon;
use crate::permalink::{MAX_EXAMPLES, MAX_TEXT_BYTES, accepts, can_add, refused};
use crate::shell::{Entry, entry_for, lineage, parse_span, snippet, sync_text};
use crate::state::{AppState, ExampleInput, Expect, use_app_state};
use crate::verdict::{self, Verdict, Want};
use leptos::prelude::*;
use trace_contract::{Example, Status};

/// The expectation as the verdict module takes it.
fn want(expect: &Expect) -> Option<Want<'_>> {
    match expect {
        Expect::None => None,
        Expect::Parses => Some(Want::Parses),
        Expect::Fails => Some(Want::Fails),
        Expect::Shows(v) => Some(Want::Shows(v)),
    }
}

fn expect_of(want: Want<'_>) -> Expect {
    match want {
        Want::Parses => Expect::Parses,
        Want::Fails => Expect::Fails,
        Want::Shows(v) => Expect::Shows(v.to_string()),
    }
}

/// The trace's result for example `i`, if it was run on this very tab and text.
fn result_for(state: AppState, i: usize) -> Option<Entry> {
    state.last_trace.with(|doc| {
        let doc = doc.as_ref()?;
        state.trace_run.with(|run| {
            state.examples.with(|ex| ex.get(i).and_then(|e| Entry::find(doc, &run.ids, e.id, &e.text, false)))
        })
    })
}

/// Example `i`'s dot: ok or fail, if it has a result. Reads the entry in
/// place; a tab's dot needs nothing else from the example.
fn status_for(state: AppState, i: usize) -> Option<&'static str> {
    state.last_trace.with(|doc| {
        let doc = doc.as_ref()?;
        state.trace_run.with(|run| {
            state.examples.with(|ex| {
                let e = ex.get(i)?;
                entry_for(&doc.examples, &run.ids, e.id, &e.text, false).map(ok_status)
            })
        })
    })
}

/// Every example's verdict, `None` where there is no expectation or no
/// result for its text.
fn verdicts(state: AppState) -> Memo<Vec<Option<Verdict>>> {
    Memo::new(move |_| {
        state.trace_run.with(|run| {
            state.examples.with(|ex| {
                state.last_trace.with(|doc| {
                    ex.iter()
                        .map(|e| {
                            let w = want(&e.expect)?;
                            let r = entry_for(&doc.as_ref()?.examples, &run.ids, e.id, &e.text, false)?;
                            Some(verdict::evaluate(w, r, run.limit))
                        })
                        .collect()
                })
            })
        })
    })
}

/// (passing, with an expectation).
fn tally(vs: &[Option<Verdict>], examples: &[ExampleInput]) -> (usize, usize) {
    let pass = vs.iter().filter(|v| matches!(v, Some(Verdict::Pass))).count();
    let total = examples.iter().filter(|e| e.expect != Expect::None).count();
    (pass, total)
}

fn ok_status(e: &Example) -> &'static str {
    match e.status {
        Status::Ok => "ok",
        Status::Fail | Status::Exception => "fail",
    }
}

/// The run's result in a few words, for the chip.
fn chip_words(e: &Example) -> String {
    match e.status {
        Status::Ok => {
            let len = e.input.chars().count() as u64;
            if e.consumed < len {
                format!("parses · stops at {} of {len}", e.consumed)
            } else {
                "parses".into()
            }
        }
        Status::Fail => format!("fails at {}", e.error.as_ref().map_or(e.consumed, |r| r.offset)),
        Status::Exception => "throws an exception".into(),
    }
}

/// The examples, the selected one's editor and its expectation.
#[component]
pub fn TestsPanel(
    /// Take the space the grammar leaves (the splitter fixed its height).
    #[prop(into, optional)]
    grow: Signal<bool>,
) -> impl IntoView {
    let state = use_app_state();
    let selected_index = Memo::new(move |_| {
        let id = state.selected_example.get();
        state.examples.with(|ex| ex.iter().position(|e| e.id == id))
    });
    // The editor's text, kept in step with the selected example both ways.
    // This side tracks the list too: a replaced list (the gallery, a link)
    // can keep the same index with a new text.
    let text = RwSignal::new(String::new());
    Effect::new(move |_| {
        let example =
            selected_index.get().and_then(|i| state.examples.with(|ex| ex.get(i).map(|e| e.text.clone())));
        if let Some(t) = sync_text(&text.get_untracked(), example.as_deref()) {
            text.set(t);
        }
    });
    // Why the last edit was not made, if it wasn't (a link's caps).
    let refusal = RwSignal::new(None::<String>);
    Effect::new(move |_| {
        let t = text.get();
        let Some(i) = selected_index.get_untracked() else { return };
        // An edit past what a link holds is undone with a word, never cut:
        // the editor takes back the example's text.
        let old = state.examples.with_untracked(|ex| {
            ex.get(i)
                .filter(|e| e.text != t)
                .map(|e| (!accepts(&e.text, &t, MAX_TEXT_BYTES)).then(|| e.text.clone()))
        });
        match old {
            Some(None) => {
                refusal.set(None);
                state.examples.update(|ex| ex[i].text = t);
            }
            Some(Some(old)) => {
                refusal.set(Some(refused("A test string", MAX_TEXT_BYTES)));
                text.set(old);
            }
            None => {}
        }
    });
    // A new test string clears the span selection.
    Effect::new(move |prev: Option<u32>| {
        let id = state.selected_example.get();
        if prev.is_some_and(|p| p != id) {
            state.selected_span.set(None);
            state.hovered_span.set(None);
            refusal.set(None);
        }
        id
    });
    let result = Memo::new(move |_| selected_index.get().and_then(|i| result_for(state, i)));
    let spans = Memo::new(move |_| result.with(|r| r.as_ref().map(|r| r.spans.clone()).unwrap_or_default()));
    // The span marks, the debugger's cursor, the error caret and other views'
    // hovered range, shared with the analysis panels. None while the text on
    // screen is not the one the trace was made from.
    let (span_marks, marks) = crate::panels::analysis::test_string_marks(state, text.into());
    let span_range =
        move |id: usize| spans.with_untracked(|s| s.get(id).map(|s| (s.start as usize, s.end as usize)));
    let on_mark = Callback::new(move |(event, key): (MarkEvent, String)| match event {
        MarkEvent::Hover => {
            let id = parse_span(&key);
            state.hovered_range.set(id.and_then(span_range).map(|(a, b)| (a, b, None)));
            state.hovered_span.set(id);
        }
        MarkEvent::Leave => {
            state.hovered_span.set(None);
            state.hovered_range.set(None);
        }
        MarkEvent::Click => {
            let id = parse_span(&key);
            state.selected_span.update(|s| *s = if *s == id { None } else { id });
        }
    });
    let focus = RwSignal::new(0u32);
    let full = move || !can_add(state.examples.with(Vec::len));
    let add = move |_| {
        if !can_add(state.examples.with_untracked(Vec::len)) {
            return;
        }
        let id = state.new_example_id();
        state.examples.update(|ex| ex.push(ExampleInput { id, text: String::new(), expect: Expect::None }));
        state.selected_example.set(id);
        focus.update(|f| *f += 1);
    };
    let remove = move |id: u32| {
        let (len, at) = state.examples.with_untracked(|ex| (ex.len(), ex.iter().position(|e| e.id == id)));
        let Some(at) = at else { return };
        if len <= 1 {
            return;
        }
        if state.selected_example.get_untracked() == id {
            let next = state
                .examples
                .with_untracked(|ex| ex.get(if at + 1 < len { at + 1 } else { at - 1 }).map(|e| e.id));
            if let Some(next) = next {
                state.selected_example.set(next);
            }
        }
        state.examples.update(|ex| {
            ex.remove(at);
        });
    };
    let verdicts = verdicts(state);
    let tabs = move || state.examples.get().into_iter().enumerate().collect::<Vec<_>>();
    let count = move || {
        let (pass, total) = verdicts.with(|vs| state.examples.with(|ex| tally(vs, ex)));
        (total > 0).then(|| {
            let status = if pass == total { "ok" } else { "fail" };
            view! {
                <span
                    class="p101-count p101-tests-count"
                    data-status=status
                    title=format!("{pass} of {total} tests pass")
                >
                    {format!("{pass}/{total}")}
                </span>
            }
        })
    };
    let has_selection = move || state.selected_span.with(Option::is_some) && result.with(Option::is_some);
    view! {
        <section
            class="p101-panel"
            data-panel="tests"
            aria-label="Test strings"
            data-stale=move || state.stale.get().then_some("")
            style=move || if grow.get() { "flex: 1 1 0" } else { "flex: 0 0 auto" }
        >
            <header class="p101-panel-header">
                <h2 class="p101-panel-title">"Test string"</h2>
                <div class="p101-panel-meta">
                    <span>{move || code_points(text.with(|t| t.chars().count()))}</span>
                    <span class="p101-hint">"hover a span · click to select"</span>
                    // The editors and links turn CR and CRLF into a newline
                    // (`permalink::newlines`), so marks line up.
                    <span
                        class="p101-hint"
                        title="A CR or CRLF you type, paste or open in a link becomes \\n, so the parser never sees \\r here: crlf, and endOfLine on \\r\\n, can't be tried."
                    >
                        "line breaks are \\n"
                    </span>
                </div>
            </header>
            <div class="p101-tabs-bar">
                <div class="p101-tabs" role="tablist" aria-label="Test strings">
                <For
                    each=tabs
                    key=|(i, e)| (*i, e.id)
                    children=move |(i, e)| {
                        let id = e.id;
                        let label = move || {
                            state.examples.with(|ex| ex.iter().find(|x| x.id == id).map(|x| snippet(&x.text, 8)))
                        };
                        let dot = Memo::new(move |_| status_for(state, i));
                        let verdict = move || verdicts.with(|vs| vs.get(i).cloned().flatten());
                        view! {
                            <button
                                class="p101-tab"
                                role="tab"
                                aria-selected=move || (state.selected_example.get() == id).to_string()
                                title=move || format!("Test string {} (Ctrl+{})", i + 1, i + 1)
                                on:click=move |_| state.selected_example.set(id)
                            >
                                <span class="p101-dot" data-status=dot></span>
                                <span>{format!("#{}", i + 1)}</span>
                                <bdi class="p101-tab-snippet">{label}</bdi>
                                {move || {
                                    verdict()
                                        .map(|v| {
                                            view! {
                                                <span class="p101-verdict" data-status=v.status() title=v.words()>
                                                    {v.mark()}
                                                </span>
                                            }
                                        })
                                }}
                                <Show when=move || state.examples.with(|ex| ex.len() > 1)>
                                    <span
                                        class="p101-tab-close"
                                        role="button"
                                        tabindex="-1"
                                        title="Remove this test string"
                                        aria-label=format!("Remove test string {}", i + 1)
                                        on:click=move |ev| {
                                            ev.stop_propagation();
                                            remove(id);
                                        }
                                    >
                                        <Icon name="close" />
                                    </span>
                                </Show>
                            </button>
                        }
                    }
                />
                </div>
                <div class="p101-tabs-end">
                    <button
                        class="p101-btn p101-btn--ghost p101-btn--sm p101-btn--icon p101-tab-add"
                        on:click=add
                        disabled=full
                        aria-label="Add a test string"
                        title=move || {
                            if full() {
                                format!("At most {MAX_EXAMPLES} test strings, the most a share link carries")
                            } else {
                                "Add a test string".to_string()
                            }
                        }
                    >
                        <Icon name="plus" />
                    </button>
                    <span class="p101-header-spacer"></span>
                    {count}
                </div>
            </div>
            <Show
                when=move || selected_index.get().is_some()
                fallback=move || {
                    view! {
                        <div class="p101-empty">
                            <p class="p101-empty-title">"No test string"</p>
                            <button class="p101-btn p101-btn--sm" on:click=add>
                                "Add one"
                            </button>
                        </div>
                    }
                }
            >
                <TestBar
                    index=Signal::derive(move || selected_index.get().unwrap_or(0))
                    result=result
                    verdicts=verdicts
                    refusal=refusal
                />
            </Show>
            <div
                class="p101-teststring p101-teststring--editor"
                class:has-selection=has_selection
                data-stale=move || state.stale.get().then_some("")
            >
                <CodeEditor
                    text=text
                    spans=span_marks
                    marks=marks
                    no_gutter=true
                    variant=Variant::TestString
                    on_mark=on_mark
                    focus=focus
                    label="Test string"
                />
            </div>
            {move || {
                refusal.get().map(|why| view! { <p class="p101-hint p101-refusal" role="status">{why}</p> })
            }}
            <Crumbs spans=spans />
        </section>
    }
}

/// The run's result for the selected string and its expectation.
#[component]
fn TestBar(
    index: Signal<usize>,
    result: Memo<Option<Entry>>,
    /// The tests panel's verdicts, shared.
    verdicts: Memo<Vec<Option<Verdict>>>,
    /// Why the last edit was not made.
    refusal: RwSignal<Option<String>>,
) -> impl IntoView {
    let state = use_app_state();
    let expect = Memo::new(move |_| state.examples.with(|ex| ex.get(index.get()).map(|e| e.expect.clone())));
    let set_expect = move |e: Expect| {
        let i = index.get_untracked();
        state.examples.update(|ex| {
            if let Some(x) = ex.get_mut(i) {
                x.expect = e;
            }
        });
    };
    let chip = move || match result.get() {
        Some(r) => {
            view! { <span class="p101-badge" data-status=ok_status(&r)>{chip_words(&r)}</span> }.into_any()
        }
        None => view! { <span class="p101-badge">"not run yet"</span> }.into_any(),
    };
    view! {
        <div class="p101-testbar">
            {chip}
            <ExpectControl
                expect=Signal::derive(move || expect.get().unwrap_or_default())
                on_change=Callback::new(set_expect)
                label=Signal::derive(move || format!("expectation for test string {}", index.get() + 1))
                current=Signal::derive(move || result.get())
                refusal=refusal
            />
            {move || {
                verdicts
                    .with(|vs| vs.get(index.get()).cloned().flatten())
                    .map(|v| {
                        view! {
                            <span class="p101-verdict p101-verdict--words" data-status=v.status()>
                                {v.mark()}
                                " "
                                {v.words()}
                            </span>
                        }
                    })
            }}
        </div>
    }
}

/// A select (none, parses, fails, shows) and, for "shows", the value.
#[component]
fn ExpectControl(
    expect: Signal<Expect>,
    on_change: Callback<Expect>,
    label: Signal<String>,
    /// The current result, to start a "shows" value from.
    current: Signal<Option<Entry>>,
    /// Why the last edit was not made.
    refusal: RwSignal<Option<String>>,
) -> impl IntoView {
    let kind = move || match expect.get() {
        Expect::None => "none",
        Expect::Parses => "parses",
        Expect::Fails => "fails",
        Expect::Shows(_) => "shows",
    };
    let pick = move |ev: leptos::ev::Event| {
        let v = event_target_value(&ev);
        on_change.run(match v.as_str() {
            "parses" => Expect::Parses,
            "fails" => Expect::Fails,
            "shows" => {
                let start =
                    current.with_untracked(|c| c.as_ref().and_then(|c| c.value.clone())).unwrap_or_default();
                Expect::Shows(start)
            }
            _ => Expect::None,
        });
    };
    let value = move || match expect.get() {
        Expect::Shows(v) => Some(v),
        _ => None,
    };
    view! {
        <span class="p101-expect">
            <select class="p101-select p101-select--auto" aria-label=label on:change=pick prop:value=kind>
                <option value="none">"no expectation"</option>
                <option value="parses">"should parse"</option>
                <option value="fails">"should fail"</option>
                <option value="shows">"should show"</option>
            </select>
            {move || {
                value()
                    .map(|v| {
                        view! {
                            <input
                                class="p101-input p101-input--mono p101-expect-value"
                                aria-label=move || format!("{}: the value", label.get())
                                placeholder="the shown value"
                                prop:value=v
                                on:input=move |ev| {
                                    let new = event_target_value(&ev);
                                    let old = match expect.get_untracked() {
                                        Expect::Shows(v) => v,
                                        _ => String::new(),
                                    };
                                    if accepts(&old, &new, MAX_TEXT_BYTES) {
                                        refusal.set(None);
                                        on_change.run(Expect::Shows(new));
                                    } else {
                                        // The state didn't change, so put the box back by hand.
                                        event_target::<web_sys::HtmlInputElement>(&ev).set_value(&old);
                                        refusal.set(Some(refused("A value", MAX_TEXT_BYTES)));
                                    }
                                }
                            />
                        }
                    })
            }}
        </span>
    }
}

/// Where the selected span sits: its labels from the top, and its range.
#[component]
fn Crumbs(spans: Memo<Vec<trace_contract::Span>>) -> impl IntoView {
    let state = use_app_state();
    let line = move || {
        let id = state.selected_span.get()?;
        spans.with(|s| {
            let l = lineage(s, id)?;
            let (_, last) = l.last()?;
            let range =
                format!("{}\u{2013}{} · {}", last.start, last.end, code_points(last.end - last.start));
            let items: Vec<(usize, String, u64, u64)> =
                l.iter().map(|&(i, s)| (i, s.name.clone(), s.start, s.end)).collect();
            Some((items, range, id))
        })
    };
    move || {
        line().map(|(items, range, current)| {
            let n = items.len();
            view! {
                <nav class="p101-crumbs" aria-label="The selected span">
                    {items
                        .into_iter()
                        .enumerate()
                        .map(|(k, (id, name, start, end))| {
                            let here = id == current;
                            view! {
                                <button
                                    class="p101-crumb"
                                    aria-current=here.then_some("true")
                                    on:click=move |_| state.selected_span.set(Some(id))
                                    on:mouseenter=move |_| {
                                        state.hovered_range.set(Some((start as usize, end as usize, None)))
                                    }
                                    on:mouseleave=move |_| state.hovered_range.set(None)
                                >
                                    {name}
                                </button>
                                {(k + 1 < n).then(|| view! { <span class="p101-crumb-sep">"›"</span> })}
                            }
                        })
                        .collect_view()}
                    <span class="p101-crumbs-range">{range}</span>
                    <button
                        class="p101-crumb"
                        title="Clear the selection (Esc)"
                        on:click=move |_| state.selected_span.set(None)
                    >
                        <Icon name="close" />
                        <span class="p101-sr-only">"Clear the selection"</span>
                    </button>
                </nav>
            }
        })
    }
}

/// Every test string with its expectation and verdict, in a table.
#[component]
pub fn UnitTestsPanel() -> impl IntoView {
    let state = use_app_state();
    let verdicts = verdicts(state);
    let summary = move || {
        let (pass, total) = verdicts.with(|vs| state.examples.with(|ex| tally(vs, ex)));
        let failing = verdicts.with(|vs| vs.iter().filter(|v| matches!(v, Some(Verdict::Fail(_)))).count());
        if total == 0 {
            "no expectations yet".to_string()
        } else if failing > 0 {
            format!("{pass} of {total} pass · {failing} failing")
        } else {
            format!("{pass} of {total} pass")
        }
    };
    let refusal = RwSignal::new(None::<String>);
    let fill = move |_| {
        let limit = state.trace_run.with_untracked(|r| r.limit);
        let mut long = 0;
        let results: Vec<Option<Expect>> = state.examples.with_untracked(|ex| {
            (0..ex.len())
                .map(|i| {
                    let r = result_for(state, i)?;
                    long += usize::from(verdict::too_long(&r, limit));
                    verdict::fill(&r, limit).map(expect_of)
                })
                .collect()
        });
        // Said, not silent: such a value would not fit in a share link.
        refusal.set((long > 0).then(|| {
            format!(
                "{long} of the values are past {} KiB, the most a share link carries: those strings expect only to parse.",
                MAX_TEXT_BYTES >> 10
            )
        }));
        state.examples.update(|ex| {
            for (e, r) in ex.iter_mut().zip(results) {
                if let Some(r) = r {
                    e.expect = r;
                }
            }
        });
    };
    let clear = move |_| state.examples.update(|ex| ex.iter_mut().for_each(|e| e.expect = Expect::None));
    let rows = move || state.examples.get().into_iter().enumerate().collect::<Vec<_>>();
    view! {
        <section class="p101-panel" data-panel="unit-tests" aria-label="Unit tests">
            <header class="p101-panel-header">
                <h2 class="p101-panel-title">"Unit tests"</h2>
                <span class="p101-hint" aria-live="polite">{summary}</span>
                <div class="p101-panel-meta">
                    <button class="p101-btn p101-btn--sm" on:click=fill title="Expect what each string does now">
                        "Fill from current results"
                    </button>
                    <button class="p101-btn p101-btn--ghost p101-btn--sm" on:click=clear>
                        "Clear"
                    </button>
                </div>
            </header>
            <div class="p101-panel-body">
                {move || {
                    refusal.get().map(|why| view! { <p class="p101-hint p101-refusal" role="status">{why}</p> })
                }}
                <table class="p101-table">
                    <thead>
                        <tr>
                            <th scope="col">"#"</th>
                            <th scope="col">"Test string"</th>
                            <th scope="col">"Expectation"</th>
                            <th scope="col">"Result"</th>
                        </tr>
                    </thead>
                    <tbody>
                        <For
                            each=rows
                            key=|(i, e)| (*i, e.id)
                            children=move |(i, e)| {
                                let id = e.id;
                                let expect = Signal::derive(move || {
                                    state.examples.with(|ex| ex.get(i).map(|e| e.expect.clone()).unwrap_or_default())
                                });
                                let on_change = Callback::new(move |x: Expect| {
                                    state.examples.update(|ex| {
                                        if let Some(e) = ex.get_mut(i) {
                                            e.expect = x;
                                        }
                                    });
                                });
                                let text = move || state.examples.with(|ex| ex.get(i).map(|e| snippet(&e.text, 40)));
                                let verdict = move || verdicts.with(|vs| vs.get(i).cloned().flatten());
                                view! {
                                    <tr aria-selected=move || (state.selected_example.get() == id).to_string()>
                                        <td>
                                            <button
                                                class="p101-btn p101-btn--ghost p101-btn--sm"
                                                title="Show this test string"
                                                on:click=move |_| state.selected_example.set(id)
                                            >
                                                {format!("#{}", i + 1)}
                                            </button>
                                        </td>
                                        <td class="p101-table-text">
                                            <bdi>{text}</bdi>
                                        </td>
                                        <td>
                                            <ExpectControl
                                                expect=expect
                                                on_change=on_change
                                                label=Signal::derive(move || {
                                                    format!("expectation for test string {}", i + 1)
                                                })
                                                current=Signal::derive(move || result_for(state, i))
                                                refusal=refusal
                                            />
                                        </td>
                                        <td>
                                            {move || match verdict() {
                                                Some(v) => {
                                                    let diff = match &v {
                                                        Verdict::Fail(verdict::Reason::Different(d)) => Some(d.clone()),
                                                        _ => None,
                                                    };
                                                    view! {
                                                        <span class="p101-verdict p101-verdict--words" data-status=v.status()>
                                                            {v.mark()}
                                                            " "
                                                            {v.words()}
                                                        </span>
                                                        {diff.map(|d| view! { <DiffView diff=d /> })}
                                                    }
                                                        .into_any()
                                                }
                                                None if expect.with(|e| *e == Expect::None) => ().into_any(),
                                                None => view! { <span class="p101-hint">"not run yet"</span> }.into_any(),
                                            }}
                                        </td>
                                    </tr>
                                }
                            }
                        />
                    </tbody>
                </table>
            </div>
        </section>
    }
}

/// The expected and the actual value around their first difference.
#[component]
fn DiffView(diff: verdict::Diff) -> impl IntoView {
    let lead = if diff.cut_before { "\u{2026}" } else { "" };
    view! {
        <dl class="p101-diff">
            <dt>"expected"</dt>
            <dd>
                {lead}
                {diff.expected.0}
                <mark>{diff.expected.1}</mark>
            </dd>
            <dt>"actual"</dt>
            <dd>
                {lead}
                {diff.actual.0}
                <mark>{diff.actual.1}</mark>
            </dd>
        </dl>
    }
}

/// `1 code point`, `3 code points`.
fn code_points<N: std::fmt::Display + PartialEq + From<u8>>(n: N) -> String {
    if n == N::from(1) { "1 code point".into() } else { format!("{n} code points") }
}
