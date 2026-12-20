//! Quick reference, a right-rail section: Text.Parsec searchable by name,
//! type or meaning, and by category (content/quickref.rs). Clicking an
//! example copies it. Owned by agent E.

use crate::content::quickref::{Category, Entry, doc_parts, search};
use crate::layout::RailSection;
use crate::panels::share::copy_text;
use leptos::prelude::*;
use std::time::Duration;

/// How an example's copy went, for its hint.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Copied {
    Done(&'static str),
    Blocked(&'static str),
}

/// One entry.
fn entry_view(e: &'static Entry, copied: RwSignal<Option<Copied>>) -> impl IntoView {
    let copy = move || {
        leptos::task::spawn_local(async move {
            let ok = copy_text(e.example).await;
            copied.set(Some(if ok { Copied::Done(e.name) } else { Copied::Blocked(e.name) }));
            set_timeout(
                move || {
                    if copied
                        .get_untracked()
                        .is_some_and(|c| c == Copied::Done(e.name) || c == Copied::Blocked(e.name))
                    {
                        copied.set(None);
                    }
                },
                Duration::from_millis(1800),
            );
        });
    };
    let doc = doc_parts(e.doc)
        .into_iter()
        .map(|(code, text)| if code { view! { <code>{text}</code> }.into_any() } else { text.into_any() })
        .collect_view();
    view! {
        <article class="p101-ref-item" data-name=e.name>
            <div class="p101-sig">
                <span class="p101-sig-name">{e.name}</span>
                " "
                <span class="p101-sig-op">"::"</span>
                " "
                <span class="p101-sig-type">{e.sig}</span>
            </div>
            <p class="p101-ref-doc">{doc}</p>
            <div
                class="p101-ref-example"
                role="button"
                tabindex="0"
                title="Copy this example"
                on:click=move |_| copy()
                on:keydown=move |ev| {
                    if ev.key() == "Enter" || ev.key() == " " {
                        ev.prevent_default();
                        copy();
                    }
                }
            >
                {e.example}
            </div>
            {move || match copied.get() {
                Some(Copied::Done(n)) if n == e.name => {
                    Some(view! { <p class="p101-hint" role="status">"Copied: paste it into the grammar."</p> })
                }
                Some(Copied::Blocked(n)) if n == e.name => {
                    Some(view! { <p class="p101-hint" role="status">"The browser blocked the copy: select the text instead."</p> })
                }
                _ => None,
            }}
        </article>
    }
}

/// Quick reference.
#[component]
pub fn QuickrefPanel() -> impl IntoView {
    let query = RwSignal::new(String::new());
    let category = RwSignal::new(Some(Category::Backtracking));
    let copied = RwSignal::new(None::<Copied>);
    let found = Memo::new(move |_| query.with(|q| search(category.get(), q)));
    let chip = move |cat: Option<Category>| {
        view! {
            <button
                class="p101-chip"
                aria-pressed=move || (category.get() == cat).to_string()
                on:click=move |_| category.set(cat)
            >
                {cat.map_or("All", Category::label)}
            </button>
        }
    };
    let chips: Vec<_> = std::iter::once(None).chain(Category::ALL.into_iter().map(Some)).map(chip).collect();
    view! {
        <RailSection
            title="Quick reference"
            panel="quickref"
            meta=Signal::derive(move || found.with(Vec::len).to_string())
        >
            <label class="p101-field" style="margin-bottom: 0">
                <span class="p101-sr-only">"Search combinators"</span>
                <input
                    class="p101-input"
                    type="search"
                    placeholder="Search combinators, e.g. sepBy"
                    prop:value=move || query.get()
                    on:input=move |ev| {
                        let q = event_target_value(&ev);
                        // A search looks through every category.
                        if !q.trim().is_empty() {
                            category.set(None);
                        }
                        query.set(q);
                    }
                />
            </label>
            <div class="p101-ref-cats" role="group" aria-label="Categories">
                {chips}
            </div>
            <p class="p101-hint">
                <code>"Parser a"</code>
                " is "
                <code>"Parsec String () a"</code>
                ". Click an example to copy it."
            </p>
            {move || {
                let list = found.get();
                if list.is_empty() {
                    view! {
                        <p class="p101-empty">
                            {move || format!("Nothing matches \u{201c}{}\u{201d}.", query.get().trim())}
                        </p>
                    }
                        .into_any()
                } else {
                    list.into_iter().map(|e| entry_view(e, copied)).collect_view().into_any()
                }
            }}
        </RailSection>
    }
}
