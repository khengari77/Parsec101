//! The debugger, shown in the main column in Debugger mode. Owned by agent
//! D; the bootstrap's placeholder.

use leptos::prelude::*;

/// The debugger.
#[component]
pub fn DebuggerPanel() -> impl IntoView {
    view! {
        <section class="p101-panel" data-panel="debugger" aria-label="Debugger">
            <header class="p101-panel-header">
                <h2 class="p101-panel-title">"Debugger"</h2>
            </header>
            <div class="p101-panel-body">
                <p class="p101-empty">"Not built yet."</p>
            </div>
        </section>
    }
}
