//! Error, a right- or left-rail section. Owned by agent D; the
//! bootstrap's placeholder.

use crate::layout::RailSection;
use leptos::prelude::*;

/// Error.
#[component]
pub fn ErrorPanel() -> impl IntoView {
    view! {
        <RailSection title="Error" panel="error">
            <p class="p101-empty">"Not built yet."</p>
        </RailSection>
    }
}
