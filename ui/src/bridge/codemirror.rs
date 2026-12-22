//! CodeMirror 6, from `ui/js/codemirror.js` (bundled into
//! `ui/js/dist/p101-codemirror.js` by `ui/js/build.mjs`; wasm-bindgen ships
//! it with the app, nothing comes from a CDN).
//!
//! Two levels:
//!
//! - [`Editor`]: one CodeMirror view in an element. Get and set the text, a
//!   change callback, marks, diagnostics, a caret marker, read-only.
//! - [`CodeEditor`]: a Leptos component that keeps an editor in sync with
//!   signals. Most panels want this.
//!
//! Offsets are UTF-16 code units, see [`super::marks`].

use super::marks::{Echo, EditorDiagnostic, Mark, pack};
use leptos::html::Div;
use leptos::prelude::*;
use serde::Serialize;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/js/dist/p101-codemirror.js")]
extern "C" {
    /// The JavaScript editor class (`P101Editor` in codemirror.js).
    type P101Editor;

    #[wasm_bindgen(constructor)]
    fn new(parent: &web_sys::Element, options: &str, on_change: &js_sys::Function) -> P101Editor;
    #[wasm_bindgen(method, js_name = getText)]
    fn get_text(this: &P101Editor) -> String;
    #[wasm_bindgen(method, js_name = setText)]
    fn set_text(this: &P101Editor, text: &str);
    #[wasm_bindgen(method, js_name = setReadOnly)]
    fn set_read_only(this: &P101Editor, on: bool);
    #[wasm_bindgen(method, js_name = setSpans)]
    fn set_spans(this: &P101Editor, nums: &[u32], text: &str);
    #[wasm_bindgen(method, js_name = setMarks)]
    fn set_marks(this: &P101Editor, nums: &[u32], text: &str);
    #[wasm_bindgen(method, js_name = setDiagnostics)]
    fn set_diagnostics(this: &P101Editor, diags: &str);
    #[wasm_bindgen(method, js_name = setCaret)]
    fn set_caret(this: &P101Editor, pos: f64, class: &str);
    #[wasm_bindgen(method)]
    fn select(this: &P101Editor, from: f64, to: f64);
    #[wasm_bindgen(method)]
    fn focus(this: &P101Editor);
    #[wasm_bindgen(method, js_name = selectLineColumn)]
    fn select_line_column(this: &P101Editor, line: u32, column: u32);
    #[wasm_bindgen(method, js_name = setMarkHandler)]
    fn set_mark_handler(this: &P101Editor, handler: &js_sys::Function);
    #[wasm_bindgen(method)]
    fn destroy(this: &P101Editor);
}

/// The editor's look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    /// Code: `text-md`, no extra padding.
    #[default]
    Code,
    /// The test string: `text-lg`, the test string's padding, and a hover
    /// card for marks that carry `data-label` (and `data-range`,
    /// `data-meta`).
    TestString,
}

/// What the pointer did over the marks (see [`Editor::on_mark`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkEvent {
    /// It moved onto another mark (or off every mark).
    Hover,
    /// It left the editor.
    Leave,
    /// It clicked (without selecting text).
    Click,
}

/// The editor's language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// Plain text (test strings).
    #[default]
    Plain,
    /// Haskell highlighting (`@codemirror/legacy-modes`).
    Haskell,
}

/// How to make an editor.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorOptions {
    /// The first text.
    pub doc: String,
    /// The language.
    pub language: Language,
    /// Starts read-only.
    pub read_only: bool,
    /// Shows line numbers and the lint gutter (on by default in JS; `false` hides them).
    pub line_numbers: bool,
    /// Shown while the editor is empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub placeholder: String,
    /// The editable area's `aria-label`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// The look.
    pub variant: Variant,
}

#[allow(clippy::cast_precision_loss, reason = "editor offsets stay far below 2^53")]
fn num(n: usize) -> f64 {
    n as f64
}

/// One CodeMirror view. Dropping it destroys the view.
pub struct Editor {
    js: P101Editor,
    _on_change: Closure<dyn FnMut(String)>,
    on_mark: Option<Closure<dyn FnMut(String, String)>>,
}

impl Editor {
    /// Makes an editor inside `parent`. `on_change` gets the whole text after
    /// every change the user makes, not after [`Editor::set_text`].
    pub fn new(
        parent: &web_sys::Element,
        options: &EditorOptions,
        on_change: impl FnMut(String) + 'static,
    ) -> Self {
        let on_change = Closure::<dyn FnMut(String)>::new(on_change);
        let json = serde_json::to_string(options).unwrap_or_default();
        let js = P101Editor::new(parent, &json, on_change.as_ref().unchecked_ref());
        Self { js, _on_change: on_change, on_mark: None }
    }

    /// Calls `handler(event, span)` as the pointer moves over, leaves or
    /// clicks the marks that carry a `data-span` attribute. `span` is the
    /// innermost such mark's `data-span`, or empty off every mark.
    pub fn on_mark(&mut self, mut handler: impl FnMut(MarkEvent, String) + 'static) {
        let closure = Closure::<dyn FnMut(String, String)>::new(move |kind: String, span: String| {
            let event = match kind.as_str() {
                "hover" => MarkEvent::Hover,
                "leave" => MarkEvent::Leave,
                _ => MarkEvent::Click,
            };
            handler(event, span);
        });
        self.js.set_mark_handler(closure.as_ref().unchecked_ref());
        self.on_mark = Some(closure);
    }

    /// Puts the cursor at a 1-based line and column (in code points), scrolls
    /// to it and focuses the editor.
    pub fn select_line_column(&self, line: u32, column: u32) {
        self.js.select_line_column(line, column);
    }

    /// The whole text.
    #[must_use]
    pub fn text(&self) -> String {
        self.js.get_text()
    }

    /// Replaces the whole text (a no-op when it is the same). Doesn't call `on_change`.
    pub fn set_text(&self, text: &str) {
        self.js.set_text(text);
    }

    /// Makes the editor read-only or editable.
    pub fn set_read_only(&self, on: bool) {
        self.js.set_read_only(on);
    }

    /// Replaces the span layer of the marks: the many that change only with
    /// the trace (see [`super::marks::combine`]).
    pub fn set_spans(&self, marks: &[Mark]) {
        let (nums, text) = pack(marks);
        self.js.set_spans(&nums, &text);
    }

    /// Replaces the other layer of the marks: the few that change with the
    /// hover, the selection or the debugger's step. One with the
    /// `data-span` of a span mark takes its place.
    pub fn set_marks(&self, marks: &[Mark]) {
        let (nums, text) = pack(marks);
        self.js.set_marks(&nums, &text);
    }

    /// Replaces the diagnostics.
    pub fn set_diagnostics(&self, diags: &[EditorDiagnostic]) {
        self.js.set_diagnostics(&serde_json::to_string(diags).unwrap_or_default());
    }

    /// Shows a caret marker (`<span class="p101-caret">`) at a UTF-16
    /// offset, or removes it.
    pub fn set_caret(&self, pos: Option<usize>) {
        self.js.set_caret(pos.map_or(-1.0, num), "p101-caret");
    }

    /// Selects `[from, to)`, UTF-16, and scrolls to it.
    pub fn select(&self, from: usize, to: usize) {
        self.js.select(num(from), num(to));
    }

    /// Focuses the editor.
    pub fn focus(&self) {
        self.js.focus();
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        self.js.destroy();
    }
}

/// A CodeMirror editor bound to signals.
///
/// - `text`: two-way. The user's edits set it; setting it elsewhere replaces
///   the editor's text.
/// - `spans`, `marks`, `diagnostics`, `caret`, `selection`, `read_only`:
///   one-way, reapplied whenever they change. All offsets UTF-16. `spans`
///   and `marks` are the two layers of marks ([`Editor::set_spans`],
///   [`Editor::set_marks`]): keep the many that rarely change in `spans`.
///
/// ```ignore
/// <CodeEditor text=state.source language=Language::Haskell label="Parser source" />
/// ```
#[component]
pub fn CodeEditor(
    /// The text, two-way.
    text: RwSignal<String>,
    /// The language.
    #[prop(optional)]
    language: Language,
    /// Read-only.
    #[prop(into, optional)]
    read_only: MaybeProp<bool>,
    /// Hides the line numbers and the lint gutter.
    #[prop(optional)]
    no_gutter: bool,
    /// Marks that change rarely, such as a trace's spans (UTF-16).
    #[prop(into, optional)]
    spans: MaybeProp<Arc<Vec<Mark>>>,
    /// Marks that change often, such as the hover (UTF-16).
    #[prop(into, optional)]
    marks: MaybeProp<Vec<Mark>>,
    /// Diagnostics.
    #[prop(into, optional)]
    diagnostics: MaybeProp<Vec<EditorDiagnostic>>,
    /// A caret marker at a UTF-16 offset.
    #[prop(into, optional)]
    caret: MaybeProp<usize>,
    /// A selection to apply, `[from, to)` in UTF-16.
    #[prop(into, optional)]
    selection: MaybeProp<(usize, usize)>,
    /// Shown while empty.
    #[prop(into, optional)]
    placeholder: String,
    /// The `aria-label`.
    #[prop(into, optional)]
    label: String,
    /// Classes for the wrapper `<div>`.
    #[prop(into, optional)]
    class: String,
    /// The look.
    #[prop(optional)]
    variant: Variant,
    /// Hears about the pointer over marks with a `data-span` attribute.
    #[prop(into, optional)]
    on_mark: Option<Callback<(MarkEvent, String)>>,
    /// Jump to `(line, column, n)`: line and column from 1, column in code
    /// points. Change `n` to jump to the same place again.
    #[prop(into, optional)]
    goto: MaybeProp<(u32, u32, u32)>,
    /// Focus the editor whenever this changes (after the first value).
    #[prop(into, optional)]
    focus: MaybeProp<u32>,
) -> impl IntoView {
    let node = NodeRef::<Div>::new();
    let editor: Rc<RefCell<Option<Editor>>> = Rc::default();
    // Set once the editor exists, so the effects below run again then.
    let ready = RwSignal::new(false);
    // What the editor last sent, so the text effect doesn't send it back.
    let echo: Rc<RefCell<Echo>> = Rc::default();

    {
        let editor = editor.clone();
        let echo = echo.clone();
        Effect::new(move |_| {
            let Some(el) = node.get() else { return };
            if editor.borrow().is_some() {
                return;
            }
            let options = EditorOptions {
                doc: text.get_untracked(),
                language,
                read_only: read_only.get_untracked().unwrap_or(false),
                line_numbers: !no_gutter,
                placeholder: placeholder.clone(),
                label: label.clone(),
                variant,
            };
            let echo = echo.clone();
            let mut ed = Editor::new(&el, &options, move |t| {
                echo.borrow_mut().heard(&t);
                text.set(t);
            });
            if let Some(cb) = on_mark {
                ed.on_mark(move |event, span| cb.run((event, span)));
            }
            *editor.borrow_mut() = Some(ed);
            ready.set(true);
        });
    }

    let with_editor = move |f: &dyn Fn(&Editor)| {
        if let Some(ed) = editor.borrow().as_ref() {
            f(ed);
        }
    };
    let w = with_editor.clone();
    Effect::new(move |_| {
        text.with(|t| {
            if ready.get() && !echo.borrow_mut().is_echo(t) {
                w(&|ed| ed.set_text(t));
            }
        });
    });
    let w = with_editor.clone();
    Effect::new(move |_| {
        let on = read_only.get().unwrap_or(false);
        if ready.get() {
            w(&|ed| ed.set_read_only(on));
        }
    });
    let w = with_editor.clone();
    Effect::new(move |_| {
        let m = spans.get().unwrap_or_default();
        if ready.get() {
            w(&|ed| ed.set_spans(&m));
        }
    });
    let w = with_editor.clone();
    Effect::new(move |_| {
        let m = marks.get().unwrap_or_default();
        if ready.get() {
            w(&|ed| ed.set_marks(&m));
        }
    });
    let w = with_editor.clone();
    Effect::new(move |_| {
        let d = diagnostics.get().unwrap_or_default();
        if ready.get() {
            w(&|ed| ed.set_diagnostics(&d));
        }
    });
    let w = with_editor.clone();
    Effect::new(move |_| {
        let c = caret.get();
        if ready.get() {
            w(&|ed| ed.set_caret(c));
        }
    });
    let w = with_editor.clone();
    Effect::new(move |_| {
        let s = selection.get();
        if let (true, Some((from, to))) = (ready.get(), s) {
            w(&|ed| ed.select(from, to));
        }
    });
    let w = with_editor.clone();
    Effect::new(move |_| {
        let g = goto.get();
        if let (true, Some((line, column, _))) = (ready.get(), g) {
            w(&|ed| ed.select_line_column(line, column));
        }
    });
    let w = with_editor;
    Effect::new(move |prev: Option<Option<u32>>| {
        let f = focus.get();
        if ready.get() && prev.is_some_and(|p| p != f) {
            w(&|ed| ed.focus());
        }
        f
    });

    view! { <div class=format!("p101-editor {class}") node_ref=node></div> }
}
