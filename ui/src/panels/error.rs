//! Parse error. Owned by agent D; the bootstrap's placeholder.

use leptos::prelude::*;

/// Parse error.
#[component]
pub fn ErrorPanel() -> impl IntoView {
    view! {
        <section class="p101-panel" data-panel="error">
            <h2>"Parse error"</h2>
            <p>"Not built yet."</p>
        </section>
    }
}
