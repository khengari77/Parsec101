//! Examples, the left rail's gallery of grammars (content/gallery.rs), and
//! the visitor's own grammars (mine.rs). Owned by agent E.
//!
//! A click loads the grammar's source, test strings and options into the
//! state, which runs it the way an edit does. In fixture mode (no worker)
//! it loads that grammar's golden trace instead, and there are no own
//! grammars.
//!
//! "New grammar" under the list turns into a name field; Enter adds a
//! starter grammar to "Your grammars" and loads it, the way a gallery click
//! does, so the draft is kept just the same.

use crate::content::gallery::{GRAMMARS, Grammar};
use crate::layout::{Icon, RailSection};
use crate::mine::{MAX_NAME_CHARS, MyGrammars, file_name};
use crate::permalink::Link;
use crate::state::{AppState, Options, use_app_state};
use crate::{fixture, permalink};
use leptos::html;
use leptos::prelude::*;
use std::time::Duration;
use wasm_bindgen::JsCast;

/// How long a remove button asks "Remove?" before it is a × again.
const CONFIRM: Duration = Duration::from_secs(3);
/// A second press this soon (ms) after the one that asked is the same
/// gesture (a double-click), not the answer: it doesn't remove.
const SAME_PRESS_MS: f64 = 400.0;

/// What a click loads.
enum Pick {
    /// A gallery grammar.
    Builtin(&'static Grammar),
    /// One of the visitor's, by name; `focus`: move the focus to its entry.
    Mine { name: String, link: Link, focus: bool },
}

/// Loads a grammar into the state.
fn load(state: AppState, pick: Pick, saved: Option<permalink::SavedDrafts>, mine: Option<MyGrammars>) {
    // An edit of the selected own grammar that autosave hasn't saved yet.
    if let Some(m) = mine {
        m.flush(&state);
    }
    // The test editor re-reads its text only when the selected example's
    // index changes, and a new list selects index 0 again. Select nothing
    // first and fill the list on the next tick, so the editor sees a change.
    state.selected_example.set(u32::MAX);
    if let Some(_fixture) = fixture::query_param("fixture") {
        let Pick::Builtin(g) = pick else { return };
        // Keep the address bar in step, so a reload shows the same grammar.
        if let Ok(url) = web_sys::Url::new(&window().location().href().unwrap_or_default()) {
            url.search_params().set("fixture", g.name);
            url.set_hash("");
            if let Ok(history) = window().history() {
                let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url.href()));
            }
        }
        state.selected_span.set(None);
        state.debug_step.set(None);
        leptos::task::spawn_local(fixture::load(state, g.name.to_owned()));
        return;
    }
    // A share link in the address bar no longer matches.
    permalink::clear_fragment();
    state.selected_span.set(None);
    state.hovered_span.set(None);
    state.debug_step.set(None);
    set_timeout(
        move || {
            let own = match pick {
                Pick::Builtin(g) => {
                    state.source.set(g.source.to_owned());
                    state.set_example_texts(g.examples());
                    state.options.set(Options { cap: g.cap, tokens: g.tokens, ..Options::default() });
                    None
                }
                Pick::Mine { name, link, focus } => {
                    permalink::apply(&state, link);
                    Some((name, focus))
                }
            };
            // Not the visitor's draft: it mustn't replace it. (This also
            // ends the selection of an own grammar.)
            if let Some(saved) = saved {
                saved.filled(&state);
            }
            if let (Some(m), Some((name, focus))) = (mine, own) {
                m.select(name);
                if focus {
                    // Once the entry shows it is selected.
                    request_animation_frame(|| {
                        focus_selector("[data-panel=\"gallery\"] [data-mine][aria-current=\"true\"]")
                    });
                }
            }
        },
        Duration::ZERO,
    );
}

/// Focuses the first element matching `selector`.
fn focus_selector(selector: &str) {
    if let Some(el) = document()
        .query_selector(selector)
        .ok()
        .flatten()
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = el.focus();
    }
}

/// Examples.
#[component]
pub fn GalleryPanel() -> impl IntoView {
    let state = use_app_state();
    let saved = permalink::saved_drafts();
    let mine = crate::mine::my_grammars();
    let own_selected = Memo::new(move |_| mine.and_then(MyGrammars::selected));
    let current = Memo::new(move |_| {
        if own_selected.with(Option::is_some) {
            return None;
        }
        state.source.with(|s| GRAMMARS.iter().position(|g| g.source == s))
    });
    let items = GRAMMARS
        .iter()
        .enumerate()
        .map(|(i, g)| {
            view! {
                <li>
                    <button
                        class="p101-list-item"
                        title=g.blurb
                        aria-current=move || (current.get() == Some(i)).then_some("true")
                        on:click=move |_| load(state, Pick::Builtin(g), saved, mine)
                    >
                        <svg class="p101-icon" viewBox="0 0 16 16" aria-hidden="true">
                            <path d="M4 2.5h1.5L12 13.5M8 7.5L4 13.5" />
                        </svg>
                        <span class="p101-rail-label">{g.title}</span>
                        <span class="p101-list-item-meta p101-rail-label">{g.name}</span>
                    </button>
                </li>
            }
        })
        .collect_view();
    let new_button = NodeRef::<html::Button>::new();
    let own = mine.map(|m| {
        let open = move |name: String| {
            // Already on screen, maybe with an edit autosave hasn't saved yet.
            if m.is_selected(&name) {
                return;
            }
            if let Some(link) = m.link(&name) {
                load(state, Pick::Mine { name, link, focus: false }, saved, Some(m));
            }
        };
        let remove = move |name: String| {
            m.remove(&name);
            request_animation_frame(move || {
                if let Some(b) = new_button.get_untracked() {
                    let _ = b.focus();
                }
            });
        };
        view! {
            <Show when=move || !m.names().is_empty()>
                <h3 class="p101-subhead p101-mine-head p101-rail-label" id="p101-mine-head">
                    "Your grammars"
                </h3>
                <ul class="p101-list" aria-labelledby="p101-mine-head" data-testid="mine-list">
                    <For each=move || m.names() key=Clone::clone let:name>
                        <MineEntry name=name selected=own_selected open=open remove=remove />
                    </For>
                </ul>
            </Show>
            <NewGrammar
                mine=m
                button=new_button
                created=move |name, link| load(state, Pick::Mine { name, link, focus: true }, saved, Some(m))
            />
            {move || {
                m.problem().map(|why| view! { <p class="p101-hint p101-refusal p101-rail-label" role="status">{why}</p> })
            }}
        }
    });
    view! {
        <RailSection title="Examples" panel="gallery" meta=GRAMMARS.len().to_string()>
            <ul class="p101-list">{items}</ul>
            {own}
            <p class="p101-hint p101-rail-label" style="margin: var(--p101-space-2) var(--p101-space-3) 0">
                {move || match own_selected.get() {
                    Some(name) => format!("{}: your grammar, saved as you edit.", file_name(&name)),
                    None => current.get().map_or("Your own grammar.", |i| GRAMMARS[i].blurb).to_owned(),
                }}
            </p>
        </RailSection>
    }
}

/// One of the visitor's grammars: a row that loads it, and a remove button
/// that asks "Remove?" first.
#[component]
fn MineEntry(
    name: String,
    selected: Memo<Option<String>>,
    open: impl Fn(String) + Copy + 'static,
    remove: impl Fn(String) + Copy + 'static,
) -> impl IntoView {
    let confirming = RwSignal::new(false);
    let asks = StoredValue::new(0u32);
    let asked_at = StoredValue::new(0.0_f64);
    let is_selected = {
        let name = name.clone();
        move || selected.with(|s| s.as_deref() == Some(name.as_str()))
    };
    let on_remove = {
        let name = name.clone();
        move |_| {
            if confirming.get_untracked() {
                if js_sys::Date::now() - asked_at.get_value() >= SAME_PRESS_MS {
                    remove(name.clone());
                }
                return;
            }
            asked_at.set_value(js_sys::Date::now());
            confirming.set(true);
            asks.update_value(|n| *n += 1);
            let mine = asks.get_value();
            set_timeout(
                move || {
                    if asks.try_get_value() == Some(mine) {
                        confirming.set(false);
                    }
                },
                CONFIRM,
            );
        }
    };
    let label = {
        let name = name.clone();
        move || {
            if confirming.get() {
                format!("Remove {name} for good? Press again to remove it")
            } else {
                format!("Remove {name}")
            }
        }
    };
    let file = file_name(&name);
    view! {
        <li class="p101-mine-row" class:is-confirming=move || confirming.get()>
            <button
                class="p101-list-item"
                data-mine=name.clone()
                title=format!("{file}: your grammar, kept in this browser")
                aria-current=move || is_selected().then_some("true")
                on:click={
                    let name = name.clone();
                    move |_| open(name.clone())
                }
            >
                <Icon name="file" />
                <span class="p101-rail-label p101-mine-name">{name.clone()}</span>
                <span class="p101-list-item-meta p101-rail-label">"mine"</span>
            </button>
            <button
                class="p101-mine-remove p101-rail-label"
                data-testid="mine-remove"
                aria-label=label.clone()
                title=label
                on:click=on_remove
                on:blur=move |_| confirming.set(false)
            >
                {move || {
                    if confirming.get() { view! { <span>"Remove?"</span> }.into_any() } else { view! { <Icon name="close" /> }.into_any() }
                }}
            </button>
        </li>
    }
}

/// "New grammar": a button that turns into the name field.
#[component]
fn NewGrammar(
    mine: MyGrammars,
    /// The button, for the focus to come back to.
    button: NodeRef<html::Button>,
    /// A grammar was added: load it.
    created: impl Fn(String, Link) + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let open = RwSignal::new(false);
    let text = RwSignal::new(String::new());
    let error = RwSignal::new(None::<String>);
    let input = NodeRef::<html::Input>::new();
    let close = move |refocus: bool| {
        open.set(false);
        text.set(String::new());
        error.set(None);
        if refocus {
            request_animation_frame(move || {
                if let Some(b) = button.get_untracked() {
                    let _ = b.focus();
                }
            });
        }
    };
    let start = move |_| {
        open.set(true);
        request_animation_frame(move || {
            if let Some(i) = input.get_untracked() {
                let _ = i.focus();
            }
        });
    };
    let submit = move || match mine.create(&text.get_untracked()) {
        Ok((name, link)) => {
            close(false);
            created(name, link);
        }
        Err(why) => error.set(Some(why)),
    };
    let keydown = move |e: web_sys::KeyboardEvent| match e.key().as_str() {
        "Enter" if !e.is_composing() => {
            e.prevent_default();
            submit();
        }
        "Escape" => {
            e.prevent_default();
            e.stop_propagation();
            close(true);
        }
        _ => {}
    };
    let typed = move |e: web_sys::Event| {
        let v = event_target_value(&e);
        // Once a name was refused, say at each keystroke whether it still
        // is; an emptied field is a fresh start.
        if error.with_untracked(Option::is_some) {
            error.set(if v.trim().is_empty() { None } else { mine.check(&v).err() });
        }
        text.set(v);
    };
    let blur = move |_| {
        if text.with_untracked(|t| t.trim().is_empty()) {
            close(false);
        }
    };
    view! {
        <div class="p101-new p101-rail-label" class:is-open=move || open.get()>
            <button
                class="p101-new-button"
                node_ref=button
                data-testid="new-grammar"
                title="Start a grammar of your own, kept in this browser"
                hidden=move || open.get()
                on:click=start
            >
                <Icon name="plus" />
                <span>"New grammar"</span>
            </button>
            <Show when=move || open.get()>
                <div class="p101-new-field" data-invalid=move || error.with(Option::is_some).then_some("")>
                    <Icon name="file" />
                    <input
                        class="p101-new-input"
                        node_ref=input
                        data-testid="new-grammar-name"
                        type="text"
                        placeholder="name, e.g. csv"
                        aria-label="Name of the new grammar"
                        aria-describedby="p101-new-hint"
                        aria-invalid=move || error.with(Option::is_some).then_some("true")
                        autocomplete="off"
                        spellcheck="false"
                        maxlength=(MAX_NAME_CHARS * 2).to_string()
                        prop:value=move || text.get()
                        on:input=typed
                        on:keydown=keydown
                        on:blur=blur
                    />
                    <span class="p101-new-suffix" aria-hidden="true">".hs"</span>
                </div>
            </Show>
            <p
                class="p101-hint p101-new-hint"
                id="p101-new-hint"
                role="status"
                aria-live="polite"
                data-testid="new-grammar-hint"
                data-status=move || error.with(Option::is_some).then_some("fail")
                hidden=move || !open.get()
            >
                {move || match error.get() {
                    Some(why) => view! { <span>{why}</span> }.into_any(),
                    None => {
                        view! {
                            <kbd class="p101-kbd">"Enter"</kbd>
                            " to create · "
                            <kbd class="p101-kbd">"Esc"</kbd>
                            " to cancel"
                        }
                            .into_any()
                    }
                }}
            </p>
            <p class="p101-hint p101-new-note" data-testid="mine-note">
                "Saved in this browser only."
            </p>
        </div>
    }
}
