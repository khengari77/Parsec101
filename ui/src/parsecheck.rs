//! The parse check in the page: `crates/parse-check` (tree-sitter-haskell)
//! built as its own wasm module with its C ABI (`build-wasm.sh`), staged by
//! `ui/scripts/stage-build.sh` at the URL in `<meta name="p101-parse-check">`,
//! which carries a hash of its content.
//!
//! It isn't linked into the app's wasm because it would add 231 KB brotli
//! to the 355 KB the page waits for before it draws anything. It is fetched
//! after the worker's first answer instead, so it doesn't compete with the
//! MicroHs download either. Until it has loaded, and for good if it fails,
//! [`parses`] answers `None` and code edits wait the 700 ms they always did.

use js_sys::{Function, Object, Reflect, Uint8Array, WebAssembly};
use std::cell::RefCell;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

/// The module's exports (`parse_check::ffi`).
struct Exports {
    memory: WebAssembly::Memory,
    alloc: Function,
    free: Function,
    check: Function,
}

enum Loaded {
    No,
    Loading,
    Ready(Exports),
    /// It failed to load or to check; the 700 ms pause stays.
    Failed,
}

thread_local! {
    static CHECK: RefCell<Loaded> = const { RefCell::new(Loaded::No) };
}

/// Starts loading the module, once per page; calls `ready` once it can
/// answer. Does nothing on a site that didn't stage it.
pub fn load(ready: impl FnOnce() + 'static) {
    if !CHECK.with(|c| matches!(*c.borrow(), Loaded::No)) {
        return;
    }
    let url = staged_url();
    CHECK.with(|c| *c.borrow_mut() = if url.is_some() { Loaded::Loading } else { Loaded::Failed });
    let Some(url) = url else { return };
    leptos::task::spawn_local(async move {
        let loaded = match instantiate(&url).await {
            Ok(x) => Loaded::Ready(x),
            Err(e) => {
                leptos::logging::warn!("the parse check didn't load, so code edits wait 700 ms: {e:?}");
                Loaded::Failed
            }
        };
        let ok = matches!(loaded, Loaded::Ready(_));
        CHECK.with(|c| *c.borrow_mut() = loaded);
        if ok {
            ready();
        }
    });
}

/// Whether `source` parses, or `None` if the check can't say (not loaded).
pub fn parses(source: &str) -> Option<bool> {
    CHECK.with(|c| {
        let mut c = c.borrow_mut();
        let Loaded::Ready(x) = &*c else { return None };
        match call(x, source) {
            Ok(answer) => Some(answer),
            Err(e) => {
                leptos::logging::warn!("the parse check failed, so code edits wait 700 ms: {e:?}");
                *c = Loaded::Failed;
                None
            }
        }
    })
}

/// The content of `<meta name="p101-parse-check">`, a URL relative to the page.
fn staged_url() -> Option<String> {
    web_sys::window()?
        .document()?
        .query_selector("meta[name=p101-parse-check]")
        .ok()??
        .get_attribute("content")
}

async fn instantiate(url: &str) -> Result<Exports, JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let resp: web_sys::Response = JsFuture::from(window.fetch_with_str(url)).await?.dyn_into()?;
    if !resp.ok() {
        return Err(format!("HTTP {} for {url}", resp.status()).into());
    }
    // Compiled from the bytes, not streamed, so it doesn't depend on the host
    // serving .wasm as application/wasm.
    let bytes = JsFuture::from(resp.array_buffer()?).await?;
    let module: WebAssembly::Module = JsFuture::from(WebAssembly::compile(&bytes)).await?.dyn_into()?;
    let instance: WebAssembly::Instance =
        JsFuture::from(WebAssembly::instantiate_module(&module, &Object::new())).await?.dyn_into()?;
    let exports = instance.exports();
    let get = |name: &str| Reflect::get(&exports, &name.into());
    Ok(Exports {
        memory: get("memory")?.dyn_into()?,
        alloc: get("p101_alloc")?.dyn_into()?,
        free: get("p101_free")?.dyn_into()?,
        check: get("p101_check")?.dyn_into()?,
    })
}

/// `p101_check` on `source`: copies it into the module's memory, checks it
/// and frees the copy.
fn call(x: &Exports, source: &str) -> Result<bool, JsValue> {
    let len = u32::try_from(source.len()).map_err(|_| "source too long")?;
    let ptr = x.alloc.call1(&JsValue::NULL, &len.into())?;
    let at = ptr.as_f64().and_then(offset).ok_or("p101_alloc returned no pointer")?;
    // The buffer is taken after the allocation, which may have grown (and so
    // replaced) it.
    Uint8Array::new_with_byte_offset_and_length(&x.memory.buffer(), at, len).copy_from(source.as_bytes());
    let answer = x.check.call2(&JsValue::NULL, &ptr, &len.into());
    x.free.call2(&JsValue::NULL, &ptr, &len.into())?;
    // 0 parses, 1 doesn't; 2 (not UTF-8) can't happen for a &str.
    match answer?.as_f64() {
        Some(0.0) => Ok(true),
        Some(1.0) => Ok(false),
        other => Err(format!("p101_check answered {other:?}").into()),
    }
}

/// A wasm32 pointer as JavaScript sees it: an i32, so one past 2 GiB is
/// negative.
#[allow(clippy::cast_possible_truncation, reason = "a whole number in i32's range")]
fn offset(p: f64) -> Option<u32> {
    (p.fract() == 0.0 && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&p))
        .then(|| (p as i32).cast_unsigned())
}
