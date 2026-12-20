//! Examples, a right- or left-rail section. Owned by agent E; the
//! bootstrap's placeholder.

use crate::layout::RailSection;
use leptos::prelude::*;

/// Examples.
#[component]
pub fn GalleryPanel() -> impl IntoView {
    view! {
        <RailSection title="Examples" panel="gallery">
            <p class="p101-empty">"Not built yet."</p>
        </RailSection>
    }
}
