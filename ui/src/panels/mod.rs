//! The panels, one module each (ui/CONTRACT.md, "Ownership"). Add a panel
//! with one line here; the integrator settles conflicts in this file.

pub mod analysis;
pub mod debugger;
pub mod error;
pub mod explain;
pub mod gallery;
pub mod match_info;
pub mod quickref;
pub mod settings;
pub mod share;
pub mod source;
pub mod status;
pub mod tests;
pub mod windowed;

/// `aria-level` for a tree row `depth` levels down (1 at the top). The view
/// macro has no name for this attribute: it turns `aria-*` into a method
/// that tachys doesn't define, and `attr:` on an element is kept as part
/// of the attribute's name.
pub fn aria_level(depth: u64) -> leptos::tachys::html::attribute::custom::CustomAttr<&'static str, String> {
    leptos::tachys::html::attribute::custom::custom_attribute(
        "aria-level",
        depth.saturating_add(1).to_string(),
    )
}
