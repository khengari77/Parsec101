//! Share: the header's permalink button. Owned by agent E; the
//! bootstrap's placeholder.

use leptos::prelude::*;

/// The share button.
#[component]
pub fn SharePanel() -> impl IntoView {
    view! {
        <button class="p101-btn p101-btn--sm" data-panel="share" disabled title="Not built yet">
            "Share"
        </button>
    }
}
