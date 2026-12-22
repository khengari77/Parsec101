//! What the windowed lists (the debugger's timeline, the span tree) share:
//! where the viewport is over the list, kept by its scroller's scroll and
//! size, and the rows to draw from it (the math is `crate::viewport`).
//! Each row is `position: absolute` at its index times the row height
//! (`.p101-windowed` in base.css), so only the rows in view are in the DOM.

use crate::viewport;
use leptos::prelude::*;
use std::ops::Range;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

/// Rows drawn past each edge of the viewport.
pub const OVERSCAN: usize = 10;

/// The part of a list in view, in the list's coordinates.
#[derive(Clone, Copy)]
pub struct View {
    /// The viewport's top from the list's top (negative while the list
    /// starts below it).
    pub top: RwSignal<f64>,
    /// The viewport's height. Until measured, the window's: no scroller
    /// shows more, so the first rows drawn are all that the measure keeps
    /// (a short list is drawn once, not again for its last rows).
    pub height: RwSignal<f64>,
}

/// The listeners of a watched list, removed when its owner is cleaned up.
struct Watch {
    scroller: web_sys::HtmlElement,
    on_scroll: Closure<dyn FnMut()>,
    observer: web_sys::ResizeObserver,
    _on_resize: Closure<dyn FnMut()>,
}

impl View {
    /// Follows the scroller of `list` (`scroller` finds it from the list)
    /// from when `list` is mounted until the current owner is cleaned up:
    /// its scroll, its size (a window that grows), the list's size, and the
    /// size of each of its children (the step card above the timeline, any
    /// rail section above the list that opens, closes or changes height).
    /// A child added to the scroller later is not watched.
    pub fn watch(
        list: NodeRef<leptos::html::Ul>,
        scroller: fn(&web_sys::Element) -> Option<web_sys::HtmlElement>,
    ) -> Self {
        let screen = window().inner_height().ok().and_then(|h| h.as_f64()).unwrap_or(0.0);
        let view = Self { top: RwSignal::new(0.0), height: RwSignal::new(screen) };
        let watch = StoredValue::new_local(None::<Watch>);
        list.on_load(move |ul| {
            let ul: web_sys::Element = ul.unchecked_into();
            let Some(s) = scroller(&ul) else { return };
            let measure = {
                let (ul, s) = (ul.clone(), s.clone());
                move || view.measure(&ul, &s)
            };
            let on_scroll = Closure::<dyn FnMut()>::new(measure.clone());
            let on_resize = Closure::<dyn FnMut()>::new(measure);
            let _ = s.add_event_listener_with_callback("scroll", on_scroll.as_ref().unchecked_ref());
            let Ok(observer) = web_sys::ResizeObserver::new(on_resize.as_ref().unchecked_ref()) else {
                return;
            };
            observer.observe(&s);
            observer.observe(&ul);
            // The scroller's children too: in the right rail, a panel above
            // the list that grows or shrinks (a collapsed span-tree node,
            // the error panel filling in) moves the list without a scroll.
            let kids = s.children();
            for i in 0..kids.length() {
                if let Some(kid) = kids.item(i) {
                    observer.observe(&kid);
                }
            }
            watch.set_value(Some(Watch { scroller: s, on_scroll, observer, _on_resize: on_resize }));
        });
        on_cleanup(move || {
            if let Some(Some(w)) = watch.try_update_value(Option::take) {
                let _ = w
                    .scroller
                    .remove_event_listener_with_callback("scroll", w.on_scroll.as_ref().unchecked_ref());
                w.observer.disconnect();
            }
        });
        view
    }

    /// Reads where `scroller`'s viewport is over `list`.
    pub fn measure(self, list: &web_sys::Element, scroller: &web_sys::HtmlElement) {
        let inner = scroller.get_bounding_client_rect().top() + f64::from(scroller.client_top());
        self.top.set(inner - list.get_bounding_client_rect().top());
        self.height.set(f64::from(scroller.client_height()));
    }

    /// The rows to draw of a list of `len()` rows of height `row`.
    pub fn rows(self, row: f64, len: impl Fn() -> usize + Send + Sync + 'static) -> Memo<Range<usize>> {
        Memo::new(move |_| viewport::visible(self.top.get(), self.height.get(), row, len(), OVERSCAN))
    }
}

/// A windowed list's style: its whole height, and the row height for its
/// rows.
pub fn list_style(len: usize, row: f64) -> String {
    format!("height: {}px; --p101-row-h: {row}px", len as f64 * row)
}

/// A row's place in a windowed list.
pub fn row_top(k: usize, row: f64) -> String {
    format!("top: {}px", k as f64 * row)
}
