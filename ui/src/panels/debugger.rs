//! Debugger. Owned by agent D; the bootstrap's placeholder.

use leptos::prelude::*;

/// Debugger.
#[component]
pub fn DebuggerPanel() -> impl IntoView {
    view! {
        <section class="p101-panel" data-panel="debugger">
            <h2>"Debugger"</h2>
            <p>"Not built yet."</p>
        </section>
    }
}
