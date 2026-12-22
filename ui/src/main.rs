//! Parsec101's browser app: Leptos with client-side rendering, built by
//! trunk (ui/README.md). The module layout and who owns what are in
//! ui/CONTRACT.md.
//!
//! The app exists only on wasm32. On other targets only the pure modules
//! (`derive`, `bridge::marks`, `content`, `mine`'s rules, `permalink`'s codec, `raw`, `supersede`, `syntax`, `trace`, `viewport`) build, so
//! `cargo test -p ui` runs their tests natively and the workspace's native
//! checks never compile Leptos.

#[cfg(target_arch = "wasm32")]
mod app;
#[allow(dead_code, reason = "the bridge's whole API; panels use it as they land")]
mod bridge;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod content;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod derive;
#[cfg(target_arch = "wasm32")]
mod fixture;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod keys;
#[cfg(target_arch = "wasm32")]
mod layout;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod mine;
#[cfg(target_arch = "wasm32")]
mod panels;
#[cfg(target_arch = "wasm32")]
mod parsecheck;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod permalink;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod raw;
#[cfg(target_arch = "wasm32")]
mod runtime;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod shell;
#[cfg(target_arch = "wasm32")]
#[allow(dead_code, reason = "the contract's whole state; panels use it as they land")]
mod state;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod supersede;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod syntax;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod trace;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod verdict;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod viewport;

#[cfg(target_arch = "wasm32")]
fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(app::App);
}

/// Natively there is no app: build it with trunk.
#[cfg(not(target_arch = "wasm32"))]
fn main() {}
