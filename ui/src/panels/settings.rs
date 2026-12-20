//! The Settings rail section: the run's options (`AppState::options`).
//! Changing one reruns, with the test-string pause and no compile. Owned
//! by agent C.

use crate::layout::RailSection;
use crate::state::use_app_state;
use leptos::prelude::*;

/// The engine's defaults when an option is left out (docs/runtime-protocol.md).
const DEFAULT_CAP: u64 = 2000;
const DEFAULT_LIMIT: u64 = 200;
/// Bounds, so a typo can't ask for a trace the tab can't hold.
const MAX_CAP: u64 = 50_000;
const MAX_LIMIT: u64 = 100_000;

/// `text` as a whole number in `range`, or `None`.
fn parse(text: &str, range: std::ops::RangeInclusive<u64>) -> Option<u64> {
    text.trim().replace(['_', ',', ' '], "").parse().ok().filter(|n| range.contains(n))
}

/// The engine's default is stored as `None`, so a permalink leaves it out.
fn store(n: u64, default: u64) -> Option<u64> {
    (n != default).then_some(n)
}

/// The Settings section.
#[component]
pub fn SettingsPanel() -> impl IntoView {
    let state = use_app_state();
    let options = state.options;
    let on_cap = move |ev| match parse(&event_target_value(&ev), 1..=MAX_CAP) {
        Some(n) => options.update(|o| o.cap = store(n, DEFAULT_CAP)),
        // Not a number in range: notify, so the field shows the value in force.
        None => options.update(|_| {}),
    };
    let on_limit = move |ev| match parse(&event_target_value(&ev), 0..=MAX_LIMIT) {
        Some(n) => options.update(|o| o.limit = store(n, DEFAULT_LIMIT)),
        None => options.update(|_| {}),
    };
    let on_detail = move |ev| {
        let tokens = event_target_value(&ev) == "tokens";
        if options.with_untracked(|o| o.tokens) != tokens {
            options.update(|o| o.tokens = tokens);
        }
    };
    view! {
        <RailSection title="Settings" panel="settings">
            <div class="p101-rail-label">
                <label class="p101-field">
                    <span class="p101-label">"Trace detail"</span>
                    <select
                        class="p101-select"
                        data-testid="setting-detail"
                        prop:value=move || if options.with(|o| o.tokens) { "tokens" } else { "labels" }
                        on:change=on_detail
                    >
                        <option value="labels">"Labels"</option>
                        <option value="tokens">"Labels and tokens"</option>
                    </select>
                    <span class="p101-hint">"tokens: char, string, satisfy and the like"</span>
                </label>
                <label class="p101-field">
                    <span class="p101-label">"Event cap"</span>
                    <input
                        class="p101-input p101-input--mono"
                        data-testid="setting-cap"
                        inputmode="numeric"
                        spellcheck="false"
                        prop:value=move || options.with(|o| o.cap.unwrap_or(DEFAULT_CAP)).to_string()
                        on:change=on_cap
                    />
                    <span class="p101-hint">{format!("events kept per test string, 1 to {MAX_CAP}")}</span>
                </label>
                <label class="p101-field">
                    <span class="p101-label">"Value limit"</span>
                    <input
                        class="p101-input p101-input--mono"
                        data-testid="setting-limit"
                        inputmode="numeric"
                        spellcheck="false"
                        prop:value=move || options.with(|o| o.limit.unwrap_or(DEFAULT_LIMIT)).to_string()
                        on:change=on_limit
                    />
                    <span class="p101-hint">"characters of each shown value; 0 keeps all"</span>
                </label>
            </div>
        </RailSection>
    }
}
