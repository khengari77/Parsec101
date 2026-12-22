//! The page's frame: header, left rail, main column, right rail, status
//! bar, as in `ui/design/prototype.html` and the grid in
//! `ui/design/DESIGN.md`. Owned by agent B.
//!
//! - The left rail folds to its icon strip (the button at its foot, or
//!   Ctrl+B), the right rail hides (the header's rail button). Both rails,
//!   and the split between the grammar and the test string, can be
//!   dragged; the sizes are kept in `localStorage` under `p101-layout`.
//! - Keyboard: Ctrl/Cmd+Enter runs now, Ctrl/Alt+1..9 picks a test string,
//!   Esc clears the selected span.
//!
//! [`RailSection`] is the collapsible section every rail panel uses, and
//! [`Icon`] draws the 16px stroke icons.

use crate::panels;
use crate::state::{Mode, Theme, use_app_state};
use leptos::ev;
use leptos::html::{Aside, Div, Nav, Section};
use leptos::prelude::*;
use wasm_bindgen::JsCast;

/// Below this the right rail is a drawer (DESIGN.md, "Layout grid").
const DRAWER_BELOW: f64 = 1280.0;

/// Draggable sizes, in CSS pixels; `None` keeps the design's default.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sizes {
    left: Option<f64>,
    right: Option<f64>,
    grammar: Option<f64>,
}

impl Sizes {
    fn load() -> Self {
        let Some(text) = storage().and_then(|s| s.get_item("p101-layout").ok().flatten()) else {
            return Self::default();
        };
        let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        let get =
            |k: &str| v.get(k).and_then(serde_json::Value::as_f64).filter(|n| n.is_finite() && *n > 0.0);
        // The drag bounds below; a saved size outside them (an old or edited
        // value) would cover the page.
        Self {
            left: get("left").map(|w| w.clamp(196.0, 300.0)),
            right: get("right").map(|w| w.clamp(300.0, 520.0)),
            grammar: get("grammar").map(|h| h.max(120.0)),
        }
    }

    fn save(self) {
        let v = serde_json::json!({ "left": self.left, "right": self.right, "grammar": self.grammar });
        if let Some(s) = storage() {
            let _ = s.set_item("p101-layout", &v.to_string());
        }
    }
}

fn storage() -> Option<web_sys::Storage> {
    window().local_storage().ok().flatten()
}

fn viewport_width() -> f64 {
    window().inner_width().ok().and_then(|w| w.as_f64()).unwrap_or(1440.0)
}

/// The whole page.
#[component]
pub fn Layout() -> impl IntoView {
    let state = use_app_state();
    // Under 1280px the right rail is a drawer: start it closed there.
    let right_collapsed = RwSignal::new(viewport_width() < DRAWER_BELOW);
    let left_collapsed = RwSignal::new(false);
    let sizes = RwSignal::new(Sizes::load());
    let grammar = NodeRef::<Section>::new();
    let app = NodeRef::<Div>::new();

    keyboard(left_collapsed);

    let app_style = move || {
        let s = sizes.get();
        let mut out = String::new();
        if let Some(w) = s.left {
            out.push_str(&format!("--p101-left-rail-width: {w:.0}px;"));
        }
        if let Some(w) = s.right {
            out.push_str(&format!("--p101-right-rail-width: {w:.0}px;"));
        }
        out
    };
    // Each drag starts from the size the region has when the pointer goes
    // down and adds the pointer's travel.
    let start = StoredValue::new(0.0_f64);
    let width_of = |el: Option<web_sys::HtmlElement>| el.map_or(0.0, |e| f64::from(e.offset_width()));
    let rail_left = NodeRef::<Nav>::new();
    let rail_right = NodeRef::<Aside>::new();
    let left_start = move || {
        start.set_value(sizes.get_untracked().left.unwrap_or_else(|| width_of(rail_left.get_untracked())))
    };
    let right_start = move || {
        start.set_value(sizes.get_untracked().right.unwrap_or_else(|| width_of(rail_right.get_untracked())))
    };
    let split_start = move || {
        let h = grammar.get_untracked().map_or(300.0, |p| f64::from(p.offset_height()));
        start.set_value(sizes.get_untracked().grammar.unwrap_or(h));
    };
    let set_left = move |w: f64| sizes.update(|s| s.left = Some(w.clamp(196.0, 300.0)));
    let set_right = move |w: f64| sizes.update(|s| s.right = Some(w.clamp(300.0, 520.0)));
    let set_split = move |h: f64| {
        // Leave the test string room for its tabs and three lines.
        let room = app.get_untracked().map_or(800.0, |a| f64::from(a.offset_height())) - 48.0 - 28.0 - 300.0;
        sizes.update(|s| s.grammar = Some(h.clamp(120.0, room.max(120.0))));
    };

    view! {
        <div
            class="p101-app"
            node_ref=app
            class:is-right-collapsed=move || right_collapsed.get()
            class:is-left-collapsed=move || left_collapsed.get()
            style=app_style
        >
            <Header right_collapsed=right_collapsed />
            <nav class="p101-left-rail" aria-label="Tools" node_ref=rail_left>
                <RailSection title="Mode" panel="mode">
                    <ModeSwitch />
                </RailSection>
                <panels::gallery::GalleryPanel />
                <panels::settings::SettingsPanel />
                <div class="p101-rail-foot">
                    <button
                        class="p101-btn p101-btn--ghost p101-btn--sm"
                        data-testid="left-rail-toggle"
                        title=move || {
                            if left_collapsed.get() { "Expand the sidebar (Ctrl+B)" } else { "Collapse the sidebar (Ctrl+B)" }
                        }
                        aria-expanded=move || (!left_collapsed.get()).to_string()
                        on:click=move |_| left_collapsed.update(|c| *c = !*c)
                    >
                        <Icon name=Signal::derive(move || if left_collapsed.get() { "expand" } else { "collapse" }) />
                        <span class="p101-rail-label">"Collapse"</span>
                    </button>
                </div>
            </nav>
            <Splitter
                class="p101-splitter--left"
                label="Resize the sidebar"
                vertical=true
                hidden=Signal::derive(move || left_collapsed.get())
                on_start=left_start
                on_drag=move |d| set_left(start.get_value() + d)
                on_reset=move || sizes.update(|s| s.left = None)
                on_end=move || sizes.get_untracked().save()
            />
            <main class="p101-main">
                <panels::source::SourcePanel node_ref=grammar height=Signal::derive(move || sizes.get().grammar) />
                <Splitter
                    class="p101-splitter--split"
                    label="Resize the grammar and the test string"
                    vertical=false
                    on_start=split_start
                    on_drag=move |d| set_split(start.get_value() + d)
                    on_reset=move || sizes.update(|s| s.grammar = None)
                    on_end=move || sizes.get_untracked().save()
                />
                <panels::tests::TestsPanel grow=Signal::derive(move || sizes.get().grammar.is_some()) />
                <Show when=move || state.mode.get() == Mode::Debugger>
                    <panels::debugger::DebuggerPanel />
                </Show>
                <Show when=move || state.mode.get() == Mode::UnitTests>
                    <panels::tests::UnitTestsPanel />
                </Show>
            </main>
            <Splitter
                class="p101-splitter--right"
                label="Resize the results"
                vertical=true
                hidden=Signal::derive(move || right_collapsed.get())
                on_start=right_start
                on_drag=move |d| set_right(start.get_value() - d)
                on_reset=move || sizes.update(|s| s.right = None)
                on_end=move || sizes.get_untracked().save()
            />
            <aside
                class="p101-right-rail"
                aria-label="Results"
                node_ref=rail_right
                data-stale=move || state.stale.get().then_some("")
            >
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

/// Whether the key went to an editor, an input or a text area.
fn in_editable(e: &web_sys::KeyboardEvent) -> bool {
    e.target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .and_then(|el| el.closest(".cm-editor, input, textarea, select, [contenteditable]").ok().flatten())
        .is_some()
}

/// The page's shortcuts: Ctrl/Cmd+Enter runs now, Ctrl/Alt+1..9 picks a
/// test string, Ctrl+B folds the left rail, Esc clears the selected span.
fn keyboard(left_collapsed: RwSignal<bool>) {
    let state = use_app_state();
    let handle = window_event_listener(ev::keydown, move |e: web_sys::KeyboardEvent| {
        if e.is_composing() {
            return;
        }
        let key = e.key();
        let mod_key = e.ctrl_key() || e.meta_key();
        if mod_key && key == "Enter" {
            e.prevent_default();
            state.run_now.notify();
            return;
        }
        let digit = key.chars().next().filter(|_| key.len() == 1).and_then(|c| c.to_digit(10));
        if (mod_key || e.alt_key())
            && !e.shift_key()
            && let Some(d) = digit.filter(|d| *d >= 1)
        {
            let i = usize::try_from(d).unwrap_or(1) - 1;
            if let Some(id) = state.examples.with_untracked(|ex| ex.get(i).map(|x| x.id)) {
                e.prevent_default();
                state.selected_example.set(id);
            }
            return;
        }
        // Not while typing: Ctrl+B moves the cursor in editors on macOS.
        if mod_key && !e.shift_key() && !e.alt_key() && key.eq_ignore_ascii_case("b") && !in_editable(&e) {
            e.prevent_default();
            left_collapsed.update(|c| *c = !*c);
            return;
        }
        if key == "Escape" && state.selected_span.with_untracked(Option::is_some) {
            state.selected_span.set(None);
        }
    });
    on_cleanup(move || handle.remove());
}

/// A drag handle between two regions. `vertical`: a vertical bar that
/// resizes widths. `on_start` runs when a drag or key step begins, then
/// `on_drag` gets the travel in pixels (right or down is positive). Arrow
/// keys step by 16px; double-click or Home resets.
#[component]
fn Splitter(
    class: &'static str,
    label: &'static str,
    vertical: bool,
    #[prop(into, optional)] hidden: Signal<bool>,
    on_start: impl Fn() + Copy + 'static,
    on_drag: impl Fn(f64) + Copy + 'static,
    on_reset: impl Fn() + Copy + 'static,
    on_end: impl Fn() + Copy + 'static,
) -> impl IntoView {
    let origin = StoredValue::new(None::<f64>);
    let dragging_class = RwSignal::new(false);
    let at = move |e: &ev::PointerEvent| f64::from(if vertical { e.client_x() } else { e.client_y() });
    let down = move |e: ev::PointerEvent| {
        if e.button() != 0 {
            return;
        }
        e.prevent_default();
        if let Some(t) = e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
            let _ = t.set_pointer_capture(e.pointer_id());
        }
        on_start();
        origin.set_value(Some(at(&e)));
        dragging_class.set(true);
    };
    let moved = move |e: ev::PointerEvent| {
        if let Some(o) = origin.get_value() {
            on_drag(at(&e) - o);
        }
    };
    let up = move |_e: ev::PointerEvent| {
        if origin.get_value().is_some() {
            origin.set_value(None);
            dragging_class.set(false);
            on_end();
        }
    };
    let key = move |e: ev::KeyboardEvent| {
        let step = match (vertical, e.key().as_str()) {
            (true, "ArrowLeft") | (false, "ArrowUp") => -16.0,
            (true, "ArrowRight") | (false, "ArrowDown") => 16.0,
            (_, "Home") => {
                e.prevent_default();
                on_reset();
                on_end();
                return;
            }
            _ => return,
        };
        e.prevent_default();
        on_start();
        on_drag(step);
        on_end();
    };
    view! {
        <div
            class=format!("p101-splitter {class}")
            class:is-dragging=move || dragging_class.get()
            role="separator"
            tabindex="0"
            aria-label=label
            aria-orientation=if vertical { "vertical" } else { "horizontal" }
            title=format!("{label}: drag, or double-click to reset")
            hidden=move || hidden.get()
            on:pointerdown=down
            on:pointermove=moved
            on:pointerup=up
            on:pointercancel=up
            on:dblclick=move |_| {
                on_reset();
                on_end();
            }
            on:keydown=key
        ></div>
    }
}

/// The header: brand, engine, the actions (share, export), theme and rail.
#[component]
fn Header(right_collapsed: RwSignal<bool>) -> impl IntoView {
    let state = use_app_state();
    let toggle_theme = move |_| {
        let next = if is_dark(state.theme.get_untracked()) { Theme::Light } else { Theme::Dark };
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
            <span class="p101-engine" title="The parser library and the stream type">
                <span class="p101-engine-label">"engine"</span>
                "parsec-traced 3.1.18.0 · String"
            </span>
            <span class="p101-header-spacer"></span>
            <div class="p101-header-actions">
                <span class="p101-hint">
                    "runs as you type · " <kbd class="p101-kbd">"Ctrl"</kbd> " " <kbd class="p101-kbd">"Enter"</kbd>
                    " runs now"
                </span>
                <panels::share::SharePanel />
                <button
                    class="p101-btn p101-btn--icon p101-btn--ghost"
                    title="Switch between the light and dark themes"
                    data-testid="theme-toggle"
                    on:click=toggle_theme
                >
                    <Icon name="theme" />
                    <span class="p101-sr-only">"Switch theme"</span>
                </button>
                <button
                    class="p101-btn p101-btn--icon p101-btn--ghost"
                    title="Show or hide the results"
                    data-testid="rail-toggle"
                    aria-pressed=move || (!right_collapsed.get()).to_string()
                    on:click=move |_| right_collapsed.update(|c| *c = !*c)
                >
                    <Icon name="rail" />
                    <span class="p101-sr-only">"Show or hide the results"</span>
                </button>
            </div>
        </header>
    }
}

/// Match, Debugger or Unit tests.
#[component]
fn ModeSwitch() -> impl IntoView {
    let state = use_app_state();
    let segment = move |mode: Mode, icon: &'static str, label: &'static str| {
        view! {
            <button
                class="p101-segment"
                title=label
                aria-pressed=move || (state.mode.get() == mode).to_string()
                on:click=move |_| state.mode.set(mode)
            >
                <Icon name=icon />
                <span class="p101-rail-label">{label}</span>
            </button>
        }
    };
    view! {
        <div class="p101-segmented p101-segmented--vertical" role="group" aria-label="Mode">
            {segment(Mode::Match, "match", "Match")}
            {segment(Mode::Debugger, "debug", "Debugger")}
            {segment(Mode::UnitTests, "tests", "Unit tests")}
        </div>
    }
}

/// The SVG body of icon `name`: our own 16px strokes (the prototype's sprite).
fn icon_paths(name: &str) -> &'static str {
    match name {
        "match" => r#"<path d="M2 12.5h12M3.5 9.5h4M9 9.5h3.5M3.5 4.5h9"/>"#,
        "debug" => r#"<path d="M3 3.5l3 4.5-3 4.5M8 12.5h5"/>"#,
        "tests" => r#"<path d="M2.5 4.5l1.5 1.5 2.5-3M2.5 11l1.5 1.5 2.5-3M8.5 4.5h5M8.5 11h5"/>"#,
        "share" => {
            r#"<path d="M6.5 9.5l3-3M5 7l-1.5 1.5a2.5 2.5 0 003.5 3.5L8.5 10.5M11 9l1.5-1.5A2.5 2.5 0 009 4L7.5 5.5"/>"#
        }
        "export" => r#"<path d="M8 2.5v7.5M5 7l3 3 3-3M3 12.5h10"/>"#,
        "theme" => r#"<circle cx="8" cy="8" r="5"/><path d="M8 3a5 5 0 000 10z" fill="currentColor"/>"#,
        "rail" => r#"<rect x="2.5" y="3" width="11" height="10" rx="1.5"/><path d="M10 3v10"/>"#,
        "plus" => r#"<path d="M8 3.5v9M3.5 8h9"/>"#,
        "close" => r#"<path d="M5 5l6 6M11 5l-6 6"/>"#,
        "file" => r#"<path d="M4 2.5h5l3 3v8H4z"/><path d="M9 2.5v3h3M6 9h4M6 11.5h2.5"/>"#,
        "search" => r#"<circle cx="7" cy="7" r="4"/><path d="M10 10l3 3"/>"#,
        "lambda" => r#"<path d="M4 2.5h1.5L12 13.5M8 7.5L4 13.5"/>"#,
        "collapse" => {
            r#"<rect x="2.5" y="3" width="11" height="10" rx="1.5"/><path d="M6 3v10M10.5 6.5L9 8l1.5 1.5"/>"#
        }
        "expand" => {
            r#"<rect x="2.5" y="3" width="11" height="10" rx="1.5"/><path d="M6 3v10M9 6.5L10.5 8 9 9.5"/>"#
        }
        _ => "",
    }
}

/// A 16px stroke icon (`.p101-icon`): match, debug, tests, share, export,
/// theme, rail, plus, close, file, search, lambda, collapse, expand.
#[component]
pub fn Icon(#[prop(into)] name: Signal<&'static str>) -> impl IntoView {
    view! { <svg class="p101-icon" viewBox="0 0 16 16" aria-hidden="true" inner_html=move || icon_paths(name.get())></svg> }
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
    /// Whether it is open, for a body that costs something to fill only
    /// while it shows (then `collapsed` is ignored).
    #[prop(optional)]
    open: Option<RwSignal<bool>>,
    children: Children,
) -> impl IntoView {
    let open = open.unwrap_or_else(|| RwSignal::new(!collapsed));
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

/// Whether the page shows dark now: the state's choice, else what the head
/// script set from `localStorage`, else the OS.
fn is_dark(theme: Theme) -> bool {
    match theme {
        Theme::Dark => true,
        Theme::Light => false,
        Theme::System => match document().document_element().and_then(|r| r.get_attribute("data-theme")) {
            Some(t) if t == "dark" => true,
            Some(t) if t == "light" => false,
            _ => prefers_dark(),
        },
    }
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
