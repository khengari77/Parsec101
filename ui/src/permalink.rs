//! Share links: the source, examples and options in the URL fragment
//! (ui/CONTRACT.md, "Permalink"). Owned by agent E.
//!
//! The fragment is `{ v: 1, src, ex, opt }` as JSON, compressed with raw
//! deflate and written in base64url without padding. Each entry of `ex` is
//! `[text]`, `[text, "p"]` (should parse), `[text, "f"]` (should fail) or
//! `[text, "s", value]` (should show the value). `opt` holds `limit`, `cap`
//! and `tokens`; fields left out take their defaults.
//!
//! The codec ([`encode`], [`decode`]) is pure and tested natively; the
//! browser half (reading and writing the page's URL, the state) is wasm only.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Map, Value, json};

/// The format's version, `v`.
pub const VERSION: u64 = 1;

/// The most a fragment may inflate to, so a crafted link can't eat the tab's
/// memory. It holds the most the editors allow (they count UTF-8 bytes)
/// written in JSON's longest escape, six bytes for one (`\u0001`), and
/// 64 KiB for the keys and the options: about 20.3 MiB.
const MAX_JSON_BYTES: usize = 6 * (MAX_SOURCE_BYTES + MAX_EXAMPLES * 2 * MAX_TEXT_BYTES) + (64 << 10);
/// The bounds of the cap and the limit, in Settings and in a link, so a
/// typo or a crafted link can't ask for a trace the tab can't hold.
pub const MAX_CAP: u64 = 50_000;
pub const MAX_LIMIT: u64 = 100_000;
/// What a link may hold, so a crafted one can't freeze the tab: each example
/// is a tab, a table row and part of every run. The editors stop here too
/// ([`can_add`], [`accepts`]), so the work is always one a link and the
/// draft can carry.
pub const MAX_EXAMPLES: usize = 100;
pub const MAX_SOURCE_BYTES: usize = 256 << 10;
/// The most bytes of UTF-8 the editors take for a test string or a "shows"
/// value. Not checked in a link: a draft from before the cap must still
/// restore. At 64 KiB, 100 strings would be past what a link inflates to.
pub const MAX_TEXT_BYTES: usize = 16 << 10;

/// Whether the tests editor may add another test string to `count`.
#[must_use]
pub fn can_add(count: usize) -> bool {
    count < MAX_EXAMPLES
}

/// Whether an editor capped at `max` bytes may take `new` in place of `old`:
/// it fits, or it is no longer than `old`, so a text already over the cap
/// can still be cut down.
#[must_use]
pub fn accepts(old: &str, new: &str, max: usize) -> bool {
    new.len() <= max || new.len() <= old.len()
}

/// What an editor says when it refuses an edit past `max` bytes.
#[must_use]
pub fn refused(what: &str, max: usize) -> String {
    format!("{what} holds at most {} KiB, the most a share link carries: that edit was not made.", max >> 10)
}

/// What an example is expected to do (mirrors `state::Expect`, which only
/// builds on wasm).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum LinkExpect {
    /// No expectation.
    #[default]
    None,
    /// The parse succeeds.
    Parses,
    /// The parse fails.
    Fails,
    /// The parse succeeds and `show`s this value.
    Shows(String),
}

/// One example of a link.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LinkExample {
    /// The test string.
    pub text: String,
    /// What it should do.
    pub expect: LinkExpect,
}

/// The run options of a link (mirrors `state::Options`).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LinkOptions {
    /// `show` cut.
    pub limit: Option<u64>,
    /// Event cap.
    pub cap: Option<u64>,
    /// Token events.
    pub tokens: bool,
}

/// Everything a link carries.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Link {
    /// The Haskell module.
    pub src: String,
    /// The examples, in order.
    pub ex: Vec<LinkExample>,
    /// The options.
    pub opt: LinkOptions,
}

/// The link as the contract's JSON value.
#[must_use]
pub fn to_json(link: &Link) -> Value {
    let ex: Vec<Value> = link
        .ex
        .iter()
        .map(|e| match &e.expect {
            LinkExpect::None => json!([e.text]),
            LinkExpect::Parses => json!([e.text, "p"]),
            LinkExpect::Fails => json!([e.text, "f"]),
            LinkExpect::Shows(v) => json!([e.text, "s", v]),
        })
        .collect();
    let mut opt = Map::new();
    if let Some(l) = link.opt.limit {
        opt.insert("limit".into(), l.into());
    }
    if let Some(c) = link.opt.cap {
        opt.insert("cap".into(), c.into());
    }
    if link.opt.tokens {
        opt.insert("tokens".into(), true.into());
    }
    json!({ "v": VERSION, "src": link.src, "ex": ex, "opt": opt })
}

/// Reads the contract's JSON value. Strict about the version and the
/// types; anything left out takes its default.
///
/// # Errors
///
/// When it isn't a version 1 link.
pub fn from_json(value: &Value) -> Result<Link, String> {
    let obj = value.as_object().ok_or("not a JSON object")?;
    match obj.get("v").and_then(Value::as_u64) {
        Some(VERSION) => {}
        Some(v) => return Err(format!("version {v}, this page reads {VERSION}")),
        None => return Err("no version".into()),
    }
    let src = match obj.get("src") {
        None => String::new(),
        Some(s) => newlines(s.as_str().ok_or("src isn't a string")?),
    };
    if src.len() > MAX_SOURCE_BYTES {
        return Err(format!("the source is over {} KiB", MAX_SOURCE_BYTES >> 10));
    }
    let mut ex = Vec::new();
    if let Some(list) = obj.get("ex") {
        let list = list.as_array().ok_or("ex isn't a list")?;
        if list.len() > MAX_EXAMPLES {
            return Err(format!("{} test strings, at most {MAX_EXAMPLES}", list.len()));
        }
        for (i, entry) in list.iter().enumerate() {
            ex.push(example(entry).map_err(|e| format!("ex[{i}]: {e}"))?);
        }
    }
    let mut opt = LinkOptions::default();
    if let Some(o) = obj.get("opt") {
        let o = o.as_object().ok_or("opt isn't an object")?;
        let num = |k: &str| -> Result<Option<u64>, String> {
            match o.get(k) {
                None | Some(Value::Null) => Ok(None),
                Some(n) => n.as_u64().map(Some).ok_or_else(|| format!("opt.{k} isn't a count")),
            }
        };
        opt.limit = num("limit")?;
        opt.cap = num("cap")?;
        if opt.limit.is_some_and(|n| n > MAX_LIMIT) {
            return Err(format!("opt.limit is over {MAX_LIMIT}"));
        }
        if opt.cap.is_some_and(|n| !(1..=MAX_CAP).contains(&n)) {
            return Err(format!("opt.cap isn't 1 to {MAX_CAP}"));
        }
        opt.tokens = match o.get("tokens") {
            None | Some(Value::Null) => false,
            Some(b) => b.as_bool().ok_or("opt.tokens isn't a boolean")?,
        };
    }
    Ok(Link { src, ex, opt })
}

fn example(entry: &Value) -> Result<LinkExample, String> {
    let parts = entry.as_array().ok_or("not a list")?;
    let text = newlines(parts.first().and_then(Value::as_str).ok_or("no text")?);
    let expect = match (parts.get(1).and_then(Value::as_str), parts.len()) {
        (None, 1) => LinkExpect::None,
        (Some("p"), 2) => LinkExpect::Parses,
        (Some("f"), 2) => LinkExpect::Fails,
        (Some("s"), 3) => LinkExpect::Shows(parts[2].as_str().ok_or("the value isn't a string")?.to_owned()),
        _ => return Err("unknown expectation".into()),
    };
    Ok(LinkExample { text, expect })
}

/// The text with each CR and CRLF made a newline, as CodeMirror makes them.
/// Text enters the state this way (links, the draft, the gallery), so the
/// editors, the run and the marks count the same characters.
#[must_use]
pub fn newlines(text: &str) -> String {
    if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text.to_owned() }
}

/// How hard a share link is deflated: it is made once, on a click, and
/// goes into a URL, so it takes the smallest output.
const LINK_LEVEL: u8 = 9;

/// How hard the draft is deflated: it is written at every pause in typing
/// and only this browser reads it back, so time counts, not bytes.
pub const DRAFT_LEVEL: u8 = 1;

/// The fragment for a link: deflated JSON in base64url, no `#`.
#[must_use]
pub fn encode(link: &Link) -> String {
    encode_at(link, LINK_LEVEL)
}

/// The draft as `autosave` stores it: [`encode`], deflated at
/// [`DRAFT_LEVEL`]. [`decode`] reads either.
#[must_use]
pub fn encode_draft(link: &Link) -> String {
    encode_at(link, DRAFT_LEVEL)
}

fn encode_at(link: &Link, level: u8) -> String {
    let json = to_json(link).to_string();
    let packed = miniz_oxide::deflate::compress_to_vec(json.as_bytes(), level);
    URL_SAFE_NO_PAD.encode(packed)
}

/// Reads a fragment, with or without its `#`.
///
/// # Errors
///
/// When it isn't base64url, doesn't inflate, is too large, or isn't a
/// version 1 link.
pub fn decode(fragment: &str) -> Result<Link, String> {
    let text = fragment.strip_prefix('#').unwrap_or(fragment).trim();
    // Tolerate padding a mail client or a person may have added.
    let text = text.trim_end_matches('=');
    if text.is_empty() {
        return Err("empty fragment".into());
    }
    let packed = URL_SAFE_NO_PAD.decode(text).map_err(|e| format!("not base64url: {e}"))?;
    let json = miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, MAX_JSON_BYTES)
        .map_err(|e| format!("doesn't inflate: {:?}", e.status))?;
    let value: Value = serde_json::from_slice(&json).map_err(|e| format!("not JSON: {e}"))?;
    from_json(&value)
}

/// When `autosave` may write the draft. The page's state
/// first comes from a share link, the draft or the defaults, and later
/// perhaps from a link pasted into the address bar. None of that is the
/// visitor's work: saving it would replace their draft with someone else's
/// shared version. So nothing is saved until the state differs from what was
/// last restored, and from then on every change is.
#[cfg(any(test, target_arch = "wasm32"))]
#[derive(Debug)]
pub struct DraftGate {
    /// What the page was last set to from outside, until the first edit.
    restored: Option<Link>,
}

#[cfg(any(test, target_arch = "wasm32"))]
impl DraftGate {
    /// The gate for a page whose state was just set to `link`.
    #[must_use]
    pub fn new(link: Link) -> Self {
        Self { restored: Some(link) }
    }

    /// The page's state was set to `link` from outside again.
    pub fn restored(&mut self, link: Link) {
        self.restored = Some(link);
    }

    /// Whether to save `now` as the draft.
    pub fn should_save(&mut self, now: &Link) -> bool {
        if self.restored.as_ref() == Some(now) {
            return false;
        }
        self.restored = None;
        true
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::*;

/// The browser half: the page's URL and the state.
#[cfg(target_arch = "wasm32")]
mod web {
    use super::{DraftGate, Link, LinkExample, LinkExpect, LinkOptions, decode, encode, encode_draft};
    use crate::state::{AppState, Expect, Options};
    use leptos::prelude::*;

    /// The state's link, read without tracking.
    #[must_use]
    pub fn from_state(state: &AppState) -> Link {
        let ex = state.examples.with_untracked(|ex| {
            ex.iter()
                .map(|e| LinkExample {
                    text: e.text.clone(),
                    expect: match &e.expect {
                        Expect::None => LinkExpect::None,
                        Expect::Parses => LinkExpect::Parses,
                        Expect::Fails => LinkExpect::Fails,
                        Expect::Shows(v) => LinkExpect::Shows(v.clone()),
                    },
                })
                .collect()
        });
        let opt =
            state.options.with_untracked(|o| LinkOptions { limit: o.limit, cap: o.cap, tokens: o.tokens });
        Link { src: state.source.get_untracked(), ex, opt }
    }

    /// Puts a link into the state: source, examples (new ids, the first
    /// selected) and options.
    pub fn apply(state: &AppState, link: Link) {
        state.selected_span.set(None);
        state.hovered_span.set(None);
        state.debug_step.set(None);
        state.source.set(link.src);
        state.set_examples(link.ex.into_iter().map(|e| {
            let expect = match e.expect {
                LinkExpect::None => Expect::None,
                LinkExpect::Parses => Expect::Parses,
                LinkExpect::Fails => Expect::Fails,
                LinkExpect::Shows(v) => Expect::Shows(v),
            };
            (e.text, expect)
        }));
        state.options.set(Options { limit: link.opt.limit, cap: link.opt.cap, tokens: link.opt.tokens });
    }

    /// Restores the state from the page's fragment. `false` when there is
    /// none or it doesn't decode (then a console warning says why).
    pub fn restore(state: &AppState) -> bool {
        let Some(hash) = window().location().hash().ok().filter(|h| h.len() > 1) else {
            return false;
        };
        match decode(&hash) {
            Ok(link) => {
                apply(state, link);
                true
            }
            Err(why) => {
                leptos::logging::warn!("Parsec101: ignoring the link in the URL fragment: {why}");
                false
            }
        }
    }

    /// Where the work in progress is kept between visits, in the link's
    /// encoding, so it is read back through the same checks as a link.
    const DRAFT_KEY: &str = "p101-draft";

    fn storage() -> Option<web_sys::Storage> {
        window().local_storage().ok().flatten()
    }

    /// Restores the work saved by [`autosave`]. `false` when there is none
    /// or it doesn't decode.
    pub fn restore_draft(state: &AppState) -> bool {
        let Some(text) = storage().and_then(|s| s.get_item(DRAFT_KEY).ok().flatten()) else {
            return false;
        };
        match decode(&text) {
            Ok(link) => {
                apply(state, link);
                true
            }
            Err(why) => {
                leptos::logging::warn!("Parsec101: ignoring the saved draft: {why}");
                false
            }
        }
    }

    /// Keeps the page's state in step with the outside, half a second after
    /// the last edit: saves it as the draft once the visitor has changed it
    /// ([`DraftGate`]), and drops a share fragment it no longer matches (a
    /// reload would bring back the shared version). A link pasted into the
    /// address bar of an open page is restored. Call it after the state has
    /// been restored.
    pub fn autosave(state: AppState) {
        let pending = StoredValue::new(None::<TimeoutHandle>);
        let gate = StoredValue::new(DraftGate::new(from_state(&state)));
        Effect::new(move |_| {
            state.source.track();
            state.examples.track();
            state.options.track();
            if let Some(h) = pending.get_value() {
                h.clear();
            }
            let handle = set_timeout_with_handle(
                move || {
                    let link = from_state(&state);
                    let hash = window().location().hash().unwrap_or_default();
                    if hash.len() > 1 && decode(&hash).ok().as_ref() != Some(&link) {
                        clear_fragment();
                    }
                    if gate.try_update_value(|g| g.should_save(&link)) == Some(true)
                        && let Some(s) = storage()
                    {
                        let _ = s.set_item(DRAFT_KEY, &encode_draft(&link));
                    }
                },
                std::time::Duration::from_millis(500),
            );
            pending.set_value(handle.ok());
        });
        let listener = window_event_listener(leptos::ev::hashchange, move |_| {
            if restore(&state) {
                gate.update_value(|g| g.restored(from_state(&state)));
            }
        });
        on_cleanup(move || listener.remove());
    }

    /// The page's URL without `fixture` in the query and without fragment:
    /// a shared link always runs for real.
    fn base_url() -> String {
        let href = window().location().href().unwrap_or_default();
        let Ok(url) = web_sys::Url::new(&href) else {
            return href.split('#').next().unwrap_or_default().to_owned();
        };
        url.search_params().delete("fixture");
        url.set_hash("");
        url.href().trim_end_matches('#').to_owned()
    }

    /// The address bar's URL without its fragment.
    fn here() -> String {
        let href = window().location().href().unwrap_or_default();
        href.split('#').next().unwrap_or_default().to_owned()
    }

    /// Writes the state into the address bar's fragment (no new history
    /// entry) and returns the link to share.
    pub fn write_fragment(state: &AppState) -> String {
        let fragment = encode(&from_state(state));
        // The address bar keeps its own query (a fixture stays a fixture on reload).
        if let Ok(history) = window().history() {
            let url = format!("{}#{fragment}", here());
            let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url));
        }
        format!("{}#{fragment}", base_url())
    }

    /// Drops the fragment from the address bar (the state no longer matches it).
    pub fn clear_fragment() {
        if window().location().hash().is_ok_and(|h| !h.is_empty())
            && let Ok(history) = window().history()
        {
            let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&here()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Link {
        Link {
            src: "module UserParser (parser) where\n\nimport Text.Parsec\n\nparser = many1 digit <?> \"n\"\n"
                .into(),
            ex: vec![
                LinkExample { text: "123".into(), expect: LinkExpect::None },
                LinkExample { text: String::new(), expect: LinkExpect::Fails },
                LinkExample { text: "4 5".into(), expect: LinkExpect::Parses },
                LinkExample {
                    text: "😀 سلام\n\t\"x\"".into(), expect: LinkExpect::Shows("\"123\"".into())
                },
            ],
            opt: LinkOptions { limit: Some(0), cap: Some(5), tokens: true },
        }
    }

    #[test]
    fn the_draft_waits_for_an_edit_after_each_restore() {
        let shared = sample();
        let mut edited = sample();
        edited.src.push_str("-- mine\n");
        let mut gate = DraftGate::new(shared.clone());
        // The restored state, however often autosave looks at it.
        assert!(!gate.should_save(&shared));
        assert!(!gate.should_save(&shared));
        // An edit, and from then on every state, even the restored one again.
        assert!(gate.should_save(&edited));
        assert!(gate.should_save(&shared));
        // A link pasted into the address bar: the same again.
        gate.restored(edited.clone());
        assert!(!gate.should_save(&edited));
        assert!(gate.should_save(&shared));
    }

    #[test]
    fn round_trips() {
        let link = sample();
        let frag = encode(&link);
        assert!(frag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'), "{frag}");
        assert_eq!(decode(&frag).unwrap(), link);
        assert_eq!(decode(&format!("#{frag}")).unwrap(), link);
    }

    #[test]
    fn round_trips_defaults() {
        let link = Link::default();
        assert_eq!(decode(&encode(&link)).unwrap(), link);
        assert_eq!(to_json(&link), json!({ "v": 1, "src": "", "ex": [], "opt": {} }));
    }

    #[test]
    fn writes_the_contract_shape() {
        let v = to_json(&sample());
        assert_eq!(v["v"], 1);
        assert_eq!(v["ex"][0], json!(["123"]));
        assert_eq!(v["ex"][1], json!(["", "f"]));
        assert_eq!(v["ex"][2], json!(["4 5", "p"]));
        assert_eq!(v["ex"][3], json!(["😀 سلام\n\t\"x\"", "s", "\"123\""]));
        assert_eq!(v["opt"], json!({ "limit": 0, "cap": 5, "tokens": true }));
    }

    #[test]
    fn fills_in_what_is_left_out() {
        let link = from_json(&json!({ "v": 1, "src": "x" })).unwrap();
        assert_eq!(link, Link { src: "x".into(), ..Link::default() });
        let link = from_json(&json!({ "v": 1, "opt": { "cap": 9 } })).unwrap();
        assert_eq!(link.opt, LinkOptions { cap: Some(9), ..LinkOptions::default() });
    }

    #[test]
    fn a_large_grammar_fits_in_a_url() {
        let src = include_str!("../../spike/grammars/expr/UserParser.hs");
        let examples: Vec<String> =
            serde_json::from_str(include_str!("../../spike/grammars/expr/examples.json")).unwrap();
        let link = Link {
            src: src.into(),
            ex: examples.into_iter().map(|text| LinkExample { text, expect: LinkExpect::None }).collect(),
            opt: LinkOptions::default(),
        };
        let frag = encode(&link);
        assert!(frag.len() < src.len(), "{} >= {}", frag.len(), src.len());
        assert_eq!(decode(&frag).unwrap(), link);
    }

    #[test]
    fn the_draft_is_deflated_lightly_and_reads_back() {
        let src = include_str!("../../spike/grammars/expr/UserParser.hs");
        let long = "(1+2)*3-4/5 ".repeat(1000);
        let link = Link {
            src: src.into(),
            ex: vec![LinkExample { text: long, expect: LinkExpect::Parses }],
            opt: LinkOptions::default(),
        };
        let draft = encode_draft(&link);
        assert_eq!(decode(&draft).unwrap(), link);
        let json = to_json(&link).to_string();
        let light =
            URL_SAFE_NO_PAD.encode(miniz_oxide::deflate::compress_to_vec(json.as_bytes(), DRAFT_LEVEL));
        assert_eq!(draft, light);
        // A share link still takes the smallest output.
        assert!(encode(&link).len() <= draft.len());
    }

    #[test]
    fn refuses_bad_fragments_without_panicking() {
        let deflate =
            |s: &str| URL_SAFE_NO_PAD.encode(miniz_oxide::deflate::compress_to_vec(s.as_bytes(), 6));
        let cases = [
            String::new(),
            "#".into(),
            "!!!not base64!!!".into(),
            "AAAA".into(),
            URL_SAFE_NO_PAD.encode(b"plain text, not deflated"),
            deflate("not json"),
            deflate("[1, 2]"),
            deflate(r#"{"src": "no version"}"#),
            deflate(r#"{"v": 2, "src": ""}"#),
            deflate(r#"{"v": 1, "src": 3}"#),
            deflate(r#"{"v": 1, "ex": [[]]}"#),
            deflate(r#"{"v": 1, "ex": [["a", "q"]]}"#),
            deflate(r#"{"v": 1, "ex": [["a", "s"]]}"#),
            deflate(r#"{"v": 1, "ex": "a"}"#),
            deflate(r#"{"v": 1, "opt": {"cap": -1}}"#),
            deflate(r#"{"v": 1, "opt": {"tokens": "yes"}}"#),
        ];
        for case in cases {
            assert!(decode(&case).is_err(), "{case:?} decoded");
        }
        // Truncating a good link never panics.
        let good = encode(&sample());
        for n in 0..good.len() {
            let _ = decode(&good[..n]);
        }
    }

    #[test]
    fn refuses_options_and_sizes_settings_would_refuse() {
        let bad = [
            json!({"v": 1, "opt": {"cap": 9_007_199_254_740_993_u64}}),
            json!({"v": 1, "opt": {"cap": 0}}),
            json!({"v": 1, "opt": {"cap": 50_001}}),
            json!({"v": 1, "opt": {"limit": 100_001}}),
            json!({"v": 1, "ex": vec![json!([""]); MAX_EXAMPLES + 1]}),
            json!({"v": 1, "src": "x".repeat(MAX_SOURCE_BYTES + 1)}),
        ];
        for v in bad {
            assert!(from_json(&v).is_err(), "accepted {v}");
        }
        let edge =
            json!({"v": 1, "opt": {"cap": 50_000, "limit": 100_000}, "ex": vec![json!([""]); MAX_EXAMPLES]});
        assert!(from_json(&edge).is_ok());
    }

    #[test]
    fn line_breaks_become_newlines() {
        // The editors turn CR and CRLF into a newline, so the state must
        // too, or every mark after a line break is drawn one place early per
        // CR, and the first keystroke changes the text without a word.
        let v = json!({"v": 1, "src": "a\r\nb\rc\n", "ex": [["[1,\r\n2]"], ["\r\r\n\n"], ["x\r", "s", "\"\\r\""]]});
        let link = from_json(&v).unwrap();
        assert_eq!(link.src, "a\nb\nc\n");
        let texts: Vec<&str> = link.ex.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, ["[1,\n2]", "\n\n\n", "x\n"]);
        // An expected value is `show` output, which writes a CR as `\r`.
        assert_eq!(link.ex[2].expect, LinkExpect::Shows("\"\\r\"".into()));
    }

    #[test]
    fn refuses_a_deflate_bomb() {
        let big = format!(r#"{{"v": 1, "src": "{}"}}"#, "a".repeat(MAX_JSON_BYTES + 10));
        let frag = URL_SAFE_NO_PAD.encode(miniz_oxide::deflate::compress_to_vec(big.as_bytes(), 9));
        assert!(decode(&frag).is_err());
    }

    #[test]
    fn the_editors_stop_at_what_a_link_holds() {
        assert!(can_add(0) && can_add(MAX_EXAMPLES - 1));
        assert!(!can_add(MAX_EXAMPLES));
        let full = "a".repeat(MAX_TEXT_BYTES);
        assert!(accepts("", &full, MAX_TEXT_BYTES));
        assert!(!accepts(&full, &format!("{full}b"), MAX_TEXT_BYTES));
        assert!(!accepts("", &format!("{full}b"), MAX_TEXT_BYTES), "a paste over the cap");
        // Bytes, not code points: the link and the draft count bytes.
        assert!(!accepts("", &"é".repeat(MAX_TEXT_BYTES / 2 + 1), MAX_TEXT_BYTES));
        // A text already over the cap (a link or a draft from before the
        // cap) can still be cut down, but not made longer.
        let over = "a".repeat(MAX_TEXT_BYTES + 10);
        assert!(accepts(&over, &over[1..], MAX_TEXT_BYTES));
        assert!(!accepts(&over[1..], &over, MAX_TEXT_BYTES));
        assert_eq!(
            refused("A test string", MAX_TEXT_BYTES),
            "A test string holds at most 16 KiB, the most a share link carries: that edit was not made."
        );
    }

    #[test]
    fn a_link_holds_the_most_the_editors_allow() {
        // Every field at its cap, in a character JSON writes as six bytes
        // (`\u0001`; the editors count the one byte of UTF-8). If the editors
        // allowed more than this, the draft of that work would be refused on
        // the next visit, and the work lost.
        let ex = LinkExample {
            text: "\u{1}".repeat(MAX_TEXT_BYTES),
            expect: LinkExpect::Shows("\u{1}".repeat(MAX_TEXT_BYTES)),
        };
        let link = Link {
            src: "\u{1}".repeat(MAX_SOURCE_BYTES),
            ex: vec![ex; MAX_EXAMPLES],
            opt: LinkOptions { limit: Some(MAX_LIMIT), cap: Some(MAX_CAP), tokens: true },
        };
        // Compared here, not by `assert_eq!`, which would print 20 MiB.
        assert_eq!(decode(&encode_draft(&link)).map(|l| l == link), Ok(true));
        assert_eq!(decode(&encode(&link)).map(|l| l == link), Ok(true));
    }
}
