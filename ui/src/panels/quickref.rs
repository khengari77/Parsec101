//! Quick reference, a right- or left-rail section. Owned by agent E; the
//! bootstrap's placeholder.

use crate::layout::RailSection;
use leptos::prelude::*;

/// Quick reference.
#[component]
pub fn QuickrefPanel() -> impl IntoView {
    view! {
        <RailSection title="Quick reference" panel="quickref">
            <p class="p101-empty">"Not built yet."</p>
        </RailSection>
    }
}
