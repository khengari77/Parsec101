//! The app: makes the state, starts the runtime or loads a fixture, and
//! renders the layout. Owned by the integrator; the bootstrap keeps it minimal.

use crate::state::AppState;
use crate::{fixture, layout, permalink, runtime};
use leptos::prelude::*;

/// The JSON grammar, the page's first content until the gallery has its own.
const DEFAULT_SOURCE: &str = include_str!("../../spike/grammars/json/UserParser.hs");
const DEFAULT_EXAMPLES: &str = include_str!("../../spike/grammars/json/examples.json");

/// The root component.
#[component]
pub fn App() -> impl IntoView {
    let state = AppState::new();
    provide_context(state);
    crate::panels::analysis::provide_analysis(state);
    if let Some(name) = fixture::query_param("fixture") {
        // Offline: a golden trace, no worker.
        provide_context(runtime::RawAnswer::default());
        leptos::task::spawn_local(fixture::load(state, name));
    } else {
        // A share link in the fragment wins over the saved draft, and the
        // draft over the default grammar.
        let from_link = permalink::restore(&state);
        if !from_link && !permalink::restore_draft(&state) {
            state.source.set(DEFAULT_SOURCE.to_owned());
            state.set_example_texts(serde_json::from_str(DEFAULT_EXAMPLES).unwrap_or_default());
        }
        // Before autosave, which saves the edits of the selected one.
        crate::mine::provide(&permalink::from_state(&state));
        permalink::autosave(state, from_link);
        runtime::start(state);
    }
    view! { <layout::Layout /> }
}
