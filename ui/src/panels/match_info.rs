//! Match information, a right- or left-rail section. Owned by agent D; the
//! bootstrap's placeholder.

use crate::layout::RailSection;
use leptos::prelude::*;

/// Match information.
#[component]
pub fn MatchInfoPanel() -> impl IntoView {
    view! {
        <RailSection title="Match information" panel="match-info">
            <p class="p101-empty">"Not built yet."</p>
        </RailSection>
    }
}
