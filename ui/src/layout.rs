//! The page's frame: header, left rail, main column, right rail, status
//! bar, as in `ui/design/prototype.html` and the grid in
//! `ui/design/DESIGN.md`. Owned by agent B; the bootstrap's version.
//!
//! [`RailSection`] is the collapsible section every rail panel uses.

use crate::panels;
use crate::state::{Mode, Theme, use_app_state};
use leptos::prelude::*;

/// The whole page.
#[component]
pub fn Layout() -> impl IntoView {
    let state = use_app_state();
    // Under 1280px the right rail is a drawer: start it closed there.
    let narrow = window().inner_width().ok().and_then(|w| w.as_f64()).is_some_and(|w| w < 1280.0);
    let right_collapsed = RwSignal::new(narrow);
    let left_collapsed = RwSignal::new(false);
    view! {
        <div
            class="p101-app"
            class:is-right-collapsed=move || right_collapsed.get()
            class:is-left-collapsed=move || left_collapsed.get()
        >
            <Header right_collapsed=right_collapsed />
            <nav class="p101-left-rail" aria-label="Tools">
                <RailSection title="Mode" panel="mode">
                    <ModeSwitch />
                </RailSection>
                <panels::gallery::GalleryPanel />
                <panels::settings::SettingsPanel />
            </nav>
            <main class="p101-main">
                <panels::source::SourcePanel />
                <panels::tests::TestsPanel />
                <Show when=move || state.mode.get() == Mode::Debugger>
                    <panels::debugger::DebuggerPanel />
                </Show>
            </main>
            <aside class="p101-right-rail" aria-label="Results">
                <panels::match_info::MatchInfoPanel />
                <panels::error::ErrorPanel />
                <panels::explain::ExplainPanel />
                <panels::quickref::QuickrefPanel />
                <panels::status::RawAnswerPanel />
            </aside>
            <panels::status::StatusPanel />
        </div>
    }
}

/// The header: brand, engine, share and the theme and rail buttons.
#[component]
fn Header(right_collapsed: RwSignal<bool>) -> impl IntoView {
    let state = use_app_state();
    let toggle_theme = move |_| {
        let dark = match state.theme.get_untracked() {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::System => prefers_dark(),
        };
        let next = if dark { Theme::Light } else { Theme::Dark };
        state.theme.set(next);
        apply_theme(next);
    };
    view! {
        <header class="p101-header">
            <a class="p101-brand" href="./" aria-label="Parsec101 home">
                <svg class="p101-brand-mark" viewBox="0 0 32 32" aria-hidden="true">
                    <rect width="32" height="32" rx="8" fill="var(--p101-accent)" />
                    <path
                        d="M9 6.5H11.6L23 23.5M16.6 14.4L9.4 23.5"
                        fill="none"
                        stroke="var(--p101-text-on-accent)"
                        stroke-width="3.2"
                        stroke-linecap="round"
                        stroke-linejoin="round"
                    />
                    <path d="M8 27.2H24" stroke="var(--p101-span-1-border)" stroke-width="2.4" stroke-linecap="round" />
                </svg>
                <span>"Parsec" <span class="p101-brand-num">"101"</span></span>
            </a>
            <span class="p101-engine" title="The parser library and stream type">
                <span class="p101-engine-label">"engine"</span>
                "parsec-traced · String"
            </span>
            <span class="p101-header-spacer"></span>
            <div class="p101-header-actions">
                <span class="p101-hint">"runs as you type"</span>
                <panels::share::SharePanel />
                <button class="p101-btn p101-btn--ghost p101-btn--sm" on:click=toggle_theme>
                    "Theme"
                </button>
                <button
                    class="p101-btn p101-btn--ghost p101-btn--sm"
                    aria-pressed=move || (!right_collapsed.get()).to_string()
                    on:click=move |_| right_collapsed.update(|c| *c = !*c)
                >
                    "Results"
                </button>
            </div>
        </header>
    }
}

/// Match or Debugger.
#[component]
fn ModeSwitch() -> impl IntoView {
    let state = use_app_state();
    let segment = move |mode: Mode, label: &'static str| {
        view! {
            <button
                class="p101-segment"
                aria-pressed=move || (state.mode.get() == mode).to_string()
                on:click=move |_| state.mode.set(mode)
            >
                <span class="p101-rail-label">{label}</span>
            </button>
        }
    };
    view! {
        <div class="p101-segmented p101-segmented--vertical" role="group" aria-label="Mode">
            {segment(Mode::Match, "Match")}
            {segment(Mode::Debugger, "Debugger")}
        </div>
    }
}

/// A rail section: a header button that folds the body away.
///
/// ```ignore
/// <RailSection title="Error" panel="error" meta=Signal::derive(|| "2 fail".to_string())>
///     ...
/// </RailSection>
/// ```
#[component]
pub fn RailSection(
    /// The header text.
    title: &'static str,
    /// `data-panel`, for tests.
    panel: &'static str,
    /// Text at the header's end, such as a count.
    #[prop(optional, into)]
    meta: MaybeProp<String>,
    /// Start folded.
    #[prop(optional)]
    collapsed: bool,
    children: Children,
) -> impl IntoView {
    let open = RwSignal::new(!collapsed);
    view! {
        <section class="p101-rail-section" data-panel=panel>
            <button
                class="p101-rail-header"
                aria-expanded=move || open.get().to_string()
                on:click=move |_| open.update(|o| *o = !*o)
            >
                <span class="p101-rail-label">{title}</span>
                <span class="p101-rail-header-meta p101-rail-label">{move || meta.get()}</span>
            </button>
            <div class="p101-rail-body">{children()}</div>
        </section>
    }
}

fn prefers_dark() -> bool {
    window().match_media("(prefers-color-scheme: dark)").ok().flatten().is_some_and(|m| m.matches())
}

/// Sets `data-theme` on `<html>` and remembers the choice, as the head
/// script in `index.html` expects.
fn apply_theme(theme: Theme) {
    let value = match theme {
        Theme::Light => Some("light"),
        Theme::Dark => Some("dark"),
        Theme::System => None,
    };
    if let Some(root) = document().document_element() {
        let _ = match value {
            Some(v) => root.set_attribute("data-theme", v),
            None => root.remove_attribute("data-theme"),
        };
    }
    if let Ok(Some(storage)) = window().local_storage() {
        let _ = match value {
            Some(v) => storage.set_item("p101-theme", v),
            None => storage.remove_item("p101-theme"),
        };
    }
}
