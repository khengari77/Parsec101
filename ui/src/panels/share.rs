//! The header's Share and Export buttons. Owned by agent E.
//!
//! - Share writes the state into the URL fragment (permalink.rs), copies
//!   the link and says so on the button for a moment.
//! - Export downloads a standalone `Main.hs` (content/export.rs), named
//!   after the grammar when it is one of the visitor's (mine.rs).
//! - "Restore your previous draft" appears while a link or the gallery has
//!   set the visitor's draft aside (permalink.rs, `Drafts`), and swaps it
//!   back.
//!
//! [`copy_text`] is the clipboard helper the quick reference uses too.

use crate::content::export;
use crate::permalink;
use crate::state::use_app_state;
use leptos::prelude::*;
use std::time::Duration;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

/// How long the button's confirmation stays.
const CONFIRM: Duration = Duration::from_millis(2200);

/// Copies `text` to the clipboard. `false` when the page may not (no
/// Clipboard API, an insecure origin, or the user refused).
pub async fn copy_text(text: &str) -> bool {
    let navigator = window().navigator();
    let has_clipboard = js_sys::Reflect::get(&navigator, &JsValue::from_str("clipboard"))
        .is_ok_and(|c| !c.is_undefined() && !c.is_null());
    if !has_clipboard {
        return false;
    }
    JsFuture::from(navigator.clipboard().write_text(text)).await.is_ok()
}

/// Offers `text` as a file download named `name`.
fn download(name: &str, mime: &str, text: &str) -> Result<(), JsValue> {
    let parts = js_sys::Array::of1(&JsValue::from_str(text));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(mime);
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &options)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let a: web_sys::HtmlAnchorElement = document().create_element("a")?.unchecked_into();
    a.set_href(&url);
    a.set_download(name);
    a.click();
    set_timeout(move || drop(web_sys::Url::revoke_object_url(&url)), Duration::from_secs(5));
    Ok(())
}

/// Share and Export.
#[component]
pub fn SharePanel() -> impl IntoView {
    let state = use_app_state();
    // What the Share button says after a click, until it reverts.
    let note = RwSignal::new(None::<&'static str>);
    let clicks = StoredValue::new(0u32);
    let share = move |_| {
        let link = permalink::write_fragment(&state);
        clicks.update_value(|n| *n += 1);
        let mine = clicks.get_value();
        leptos::task::spawn_local(async move {
            let copied = copy_text(&link).await;
            note.set(Some(if copied { "Link copied" } else { "Link in address bar" }));
            set_timeout(
                move || {
                    if clicks.get_value() == mine {
                        note.set(None);
                    }
                },
                CONFIRM,
            );
        });
    };
    // One of the visitor's grammars downloads under its own name.
    let mine = crate::mine::my_grammars();
    let file = Memo::new(move |_| {
        mine.and_then(crate::mine::MyGrammars::selected)
            .map_or_else(|| "Main.hs".to_owned(), |n| crate::mine::file_name(&n))
    });
    let export = move |_| {
        let link = permalink::from_state(&state);
        let name = file.get_untracked();
        let text = export::main_hs_as(&link.src, &link.ex, &name);
        if let Err(e) = download(&name, "text/x-haskell;charset=utf-8", &text) {
            leptos::logging::warn!("Parsec101: the {name} download failed: {e:?}");
        }
    };
    let saved = permalink::saved_drafts();
    let take_back = move |_| {
        if let Some(saved) = saved {
            saved.take_back(&state);
        }
    };
    view! {
        <Show when=move || saved.is_some_and(|s| s.offered())>
            <button
                class="p101-btn p101-btn--sm"
                data-panel="restore-draft"
                title="Put your previous draft back; what is on screen now is kept, and this button brings it back"
                on:click=take_back
            >
                "Restore your previous draft"
            </button>
        </Show>
        <button
            class="p101-btn p101-btn--primary p101-btn--sm"
            data-panel="share"
            title="Put the grammar, test strings and options in the link, and copy it"
            on:click=share
        >
            <svg class="p101-icon" viewBox="0 0 16 16" aria-hidden="true">
                <path d="M6.5 9.5l3-3M5 7l-1.5 1.5a2.5 2.5 0 003.5 3.5L8.5 10.5M11 9l1.5-1.5A2.5 2.5 0 009 4L7.5 5.5" />
            </svg>
            {move || note.get().unwrap_or("Share")}
        </button>
        <span class="p101-sr-only" aria-live="polite">{move || note.get().unwrap_or_default()}</span>
        <button
            class="p101-btn p101-btn--sm"
            data-panel="export"
            title=move || {
                let f = file.get();
                format!("Download {f}: your module and a main that runs it on the test strings (ghc {f})")
            }
            on:click=export
        >
            <svg class="p101-icon" viewBox="0 0 16 16" aria-hidden="true">
                <path d="M8 2.5v7.5M5 7l3 3 3-3M3 12.5h10" />
            </svg>
            {move || file.get()}
        </button>
    }
}
