//! Bindings to JavaScript libraries. Owned by the bootstrap (agent L).
//!
//! - [`marks`]: the plain data the editor takes (marks, diagnostics), in
//!   UTF-16 offsets. Builds on every target, so `derive.rs` can produce it.
//! - `codemirror` (wasm32 only): CodeMirror 6 through `ui/js/codemirror.js`,
//!   as an [`codemirror::Editor`] and a Leptos `<CodeEditor>` component.

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub mod marks;

#[cfg(target_arch = "wasm32")]
pub mod codemirror;
