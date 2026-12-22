//! "Your grammars": the grammars a visitor started with the gallery's
//! "New grammar" button, kept in this browser's `localStorage`.
//!
//! The key `p101-mine` holds `{ v: 1, list: [{ name, doc }] }` as JSON,
//! where `doc` is the grammar in the draft's encoding
//! ([`permalink::encode_draft`]), so it is read back through the same
//! checks and caps as a share link or the draft. A stored value this page
//! can't read (all of it or one entry) is kept under `p101-mine-bad`
//! before the key is written again, as the draft's `p101-draft-bad` is.
//!
//! The rules ([`check_name`], [`Store`]) are pure and tested natively; the
//! browser half ([`MyGrammars`]) is wasm only.

use crate::permalink::{self, Link, LinkExample, LinkExpect, decode, encode_draft};
use serde_json::{Value, json};

/// The stored format's version, `v`.
pub const VERSION: u64 = 1;
/// The most grammars the list keeps.
pub const MAX_GRAMMARS: usize = 20;
/// The most characters a name may have.
pub const MAX_NAME_CHARS: usize = 40;

/// What a new grammar starts as: a module that compiles and runs at once.
pub const STARTER_SOURCE: &str = "module UserParser (parser) where

import Text.Parsec

-- Your grammar: `parser` runs on each test string below.
-- Start here: one or more letters, and then the end of the input.
word :: Parsec String () String
word = many1 letter <?> \"word\"

parser :: Parsec String () String
parser = word <* eof
";
/// Its one test string, which parses.
pub const STARTER_TEST: &str = "hello";

/// A new grammar's link: the starter and its test string, default options.
#[must_use]
pub fn starter() -> Link {
    Link {
        src: STARTER_SOURCE.to_owned(),
        ex: vec![LinkExample { text: STARTER_TEST.to_owned(), expect: LinkExpect::None }],
        opt: permalink::LinkOptions::default(),
    }
}

/// One of the visitor's grammars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mine {
    /// Its name, as the list shows it (without `.hs`).
    pub name: String,
    /// The grammar, test strings and options.
    pub link: Link,
}

/// Whether `a` and `b` name the same grammar: names are compared without
/// regard to case.
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// `raw` trimmed, when it may name a new grammar next to `list`; else what
/// the hint line says.
///
/// # Errors
///
/// When the list is full, or the name is empty, too long, has another
/// character than letters, digits, space, `-` and `_`, or is taken.
pub fn check_name(raw: &str, list: &[Mine]) -> Result<String, String> {
    if list.len() >= MAX_GRAMMARS {
        return Err(format!("You have {MAX_GRAMMARS} grammars, the most kept: remove one first."));
    }
    let name = raw.trim();
    if name.is_empty() {
        return Err("Type a name first.".into());
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("At most {MAX_NAME_CHARS} characters."));
    }
    if !name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')) {
        return Err("Use letters, digits, spaces, - and _ only.".into());
    }
    if let Some(m) = list.iter().find(|m| same(&m.name, name)) {
        return Err(format!("You already have \u{201c}{}\u{201d}.", m.name));
    }
    Ok(name.to_owned())
}

/// The file name a grammar is downloaded as: its name with `.hs`, spaces
/// made `-` so it can be typed in a shell.
#[must_use]
pub fn file_name(name: &str) -> String {
    format!("{}.hs", name.replace(' ', "-"))
}

/// The list as the key stores it.
#[must_use]
pub fn to_text(list: &[Mine]) -> String {
    let list: Vec<Value> =
        list.iter().map(|m| json!({ "name": m.name, "doc": encode_draft(&m.link) })).collect();
    json!({ "v": VERSION, "list": list }).to_string()
}

/// Reads the key: the grammars that read, and whether all of it did. A
/// value that isn't version 1 JSON reads as none.
#[must_use]
pub fn from_text(text: &str) -> (Vec<Mine>, bool) {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return (Vec::new(), false);
    };
    let Some(entries) = value
        .as_object()
        .filter(|o| o.get("v").and_then(Value::as_u64) == Some(VERSION))
        .and_then(|o| o.get("list"))
        .and_then(Value::as_array)
    else {
        return (Vec::new(), false);
    };
    let mut list: Vec<Mine> = Vec::new();
    let mut whole = true;
    for e in entries {
        let name = e.get("name").and_then(Value::as_str);
        let link = e.get("doc").and_then(Value::as_str).and_then(|d| decode(d).ok());
        match (name, link) {
            (Some(name), Some(link))
                if list.len() < MAX_GRAMMARS && check_name(name, &list).as_deref() == Ok(name) =>
            {
                list.push(Mine { name: name.to_owned(), link });
            }
            _ => whole = false,
        }
    }
    (list, whole)
}

/// The visitor's grammars, and the rule that a stored value this page
/// can't read is never written over before it is kept elsewhere.
#[derive(Debug, Default)]
pub struct Store {
    /// The grammars, in the order they were made.
    pub list: Vec<Mine>,
    /// The stored value, when part of it didn't read.
    bad: Option<String>,
}

impl Store {
    /// The store from the key's value.
    #[must_use]
    pub fn read(text: Option<String>) -> Self {
        let Some(text) = text else {
            return Self::default();
        };
        match from_text(&text) {
            (list, true) => Self { list, bad: None },
            (list, false) => Self { list, bad: Some(text) },
        }
    }

    /// The grammar named `name`.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<&Mine> {
        self.list.iter().find(|m| m.name == name)
    }

    /// Adds a starter grammar named `raw` (trimmed), and returns that name.
    ///
    /// # Errors
    ///
    /// What [`check_name`] says.
    pub fn create(&mut self, raw: &str) -> Result<String, String> {
        let name = check_name(raw, &self.list)?;
        self.list.push(Mine { name: name.clone(), link: starter() });
        Ok(name)
    }

    /// Removes the grammar named `name`; whether there was one.
    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.list.len();
        self.list.retain(|m| m.name != name);
        self.list.len() != before
    }

    /// The grammar named `name` is now `link`; whether that changed it.
    pub fn edited(&mut self, name: &str, link: &Link) -> bool {
        match self.list.iter_mut().find(|m| m.name == name) {
            Some(m) if m.link != *link => {
                m.link = link.clone();
                true
            }
            _ => false,
        }
    }

    /// What to write under the key, or `None` while a stored value that
    /// didn't read hasn't been kept elsewhere.
    #[must_use]
    pub fn to_write(&self) -> Option<String> {
        self.bad.is_none().then(|| to_text(&self.list))
    }

    /// The stored value that didn't read, to keep before anything is written.
    #[must_use]
    pub fn bad(&self) -> Option<&str> {
        self.bad.as_deref()
    }

    /// It is kept: the key may be written.
    pub fn bad_kept(&mut self) {
        self.bad = None;
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::*;

/// The browser half: the key, the context, the selection.
#[cfg(target_arch = "wasm32")]
mod web {
    use super::{Link, Store};
    use crate::permalink::{from_state, keep_bad};
    use crate::state::AppState;
    use leptos::prelude::*;

    /// Where the grammars are kept.
    const KEY: &str = "p101-mine";
    /// Stored values this page couldn't read, one per line, kept rather
    /// than written over.
    const BAD_KEY: &str = "p101-mine-bad";

    fn storage() -> Option<web_sys::Storage> {
        window().local_storage().ok().flatten()
    }

    /// The visitor's grammars, the one selected (whose edits are saved into
    /// it), and what went wrong with the last write.
    #[derive(Clone, Copy)]
    pub struct MyGrammars {
        store: StoredValue<Store>,
        names: RwSignal<Vec<String>>,
        selected: RwSignal<Option<String>>,
        problem: RwSignal<Option<String>>,
    }

    impl MyGrammars {
        /// The names, in order (tracked).
        #[must_use]
        pub fn names(self) -> Vec<String> {
            self.names.get()
        }

        /// The selected grammar's name (tracked).
        #[must_use]
        pub fn selected(self) -> Option<String> {
            self.selected.get()
        }

        /// Why the last write failed (tracked).
        #[must_use]
        pub fn problem(self) -> Option<String> {
            self.problem.get()
        }

        /// The grammar named `name`.
        #[must_use]
        pub fn link(self, name: &str) -> Option<Link> {
            self.store.with_value(|s| s.find(name).map(|m| m.link.clone()))
        }

        /// Whether `raw` may name a new grammar (see [`super::check_name`]).
        ///
        /// # Errors
        ///
        /// What the hint line says.
        pub fn check(self, raw: &str) -> Result<String, String> {
            self.store.with_value(|s| super::check_name(raw, &s.list))
        }

        /// Adds a starter grammar named `raw`; its name and link.
        ///
        /// # Errors
        ///
        /// What the hint line says.
        pub fn create(self, raw: &str) -> Result<(String, Link), String> {
            let name =
                self.store.try_update_value(|s| s.create(raw)).unwrap_or_else(|| Err(String::new()))?;
            self.changed();
            Ok((name, super::starter()))
        }

        /// Removes the grammar named `name`.
        pub fn remove(self, name: &str) {
            if self.store.try_update_value(|s| s.remove(name)) == Some(true) {
                if self.selected.get_untracked().as_deref() == Some(name) {
                    self.selected.set(None);
                }
                self.changed();
            }
        }

        /// The screen now shows the grammar named `name`.
        pub fn select(self, name: String) {
            self.selected.set(Some(name));
        }

        /// The screen was filled from elsewhere.
        pub fn deselect(self) {
            if self.selected.get_untracked().is_some() {
                self.selected.set(None);
            }
        }

        /// Saves the screen `link` into the selected grammar.
        pub fn saved(self, link: &Link) {
            let Some(name) = self.selected.get_untracked() else {
                return;
            };
            if self.store.try_update_value(|s| s.edited(&name, link)) == Some(true) {
                self.write();
            }
        }

        /// Saves the screen now, before something else fills it (an edit
        /// made less than autosave's pause ago would be lost).
        pub fn flush(self, state: &AppState) {
            if self.selected.get_untracked().is_some() {
                self.saved(&from_state(state));
            }
        }

        fn changed(self) {
            self.names.set(self.store.with_value(|s| s.list.iter().map(|m| m.name.clone()).collect()));
            self.write();
        }

        /// Writes the list, keeping a value that didn't read first; a write
        /// that fails says so.
        fn write(self) {
            let failed = self.store.try_update_value(|s| {
                let Some(st) = storage() else {
                    return true;
                };
                if let Some(bad) = s.bad().map(str::to_owned) {
                    let old = st.get_item(BAD_KEY).ok().flatten();
                    if st.set_item(BAD_KEY, &keep_bad(old.as_deref(), &[bad])).is_err() {
                        return true;
                    }
                    s.bad_kept();
                }
                s.to_write().is_none_or(|text| st.set_item(KEY, &text).is_err())
            });
            let message = (failed != Some(false))
                .then(|| "Couldn't save your grammars in this browser (storage full or blocked): they last until you close the tab.".to_owned());
            if self.problem.get_untracked() != message {
                self.problem.set(message);
            }
        }
    }

    /// Reads the grammars and provides them; the one equal to `screen`
    /// (the draft restored on a reload) is selected.
    pub fn provide(screen: &Link) -> MyGrammars {
        let text = storage().and_then(|s| s.get_item(KEY).ok().flatten());
        let store = Store::read(text);
        if store.bad().is_some() {
            leptos::logging::warn!(
                "Parsec101: part of your saved grammars doesn't read; it is kept under {BAD_KEY}"
            );
        }
        let names = store.list.iter().map(|m| m.name.clone()).collect();
        let selected = store.list.iter().find(|m| m.link == *screen).map(|m| m.name.clone());
        let mine = MyGrammars {
            store: StoredValue::new(store),
            names: RwSignal::new(names),
            selected: RwSignal::new(selected),
            problem: RwSignal::new(None),
        };
        provide_context(mine);
        mine
    }

    /// The grammars, when the page keeps them (not in fixture mode).
    #[must_use]
    pub fn my_grammars() -> Option<MyGrammars> {
        use_context()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mine(name: &str) -> Mine {
        Mine { name: name.into(), link: Link { src: format!("-- {name}\n"), ..Link::default() } }
    }

    #[test]
    fn names_are_trimmed_short_plain_and_new() {
        let list = [mine("csv"), mine("My JSON")];
        assert_eq!(check_name("  ini file  ", &list), Ok("ini file".into()));
        assert_eq!(check_name("a-b_c 9", &list), Ok("a-b_c 9".into()));
        assert_eq!(check_name("سلام", &list), Ok("سلام".into()), "letters of any script");
        assert_eq!(check_name(&"x".repeat(MAX_NAME_CHARS), &list).map(|n| n.len()), Ok(MAX_NAME_CHARS));
        // Characters, not bytes.
        assert!(check_name(&"é".repeat(MAX_NAME_CHARS), &list).is_ok());
        let err = |raw: &str| check_name(raw, &list).unwrap_err();
        assert_eq!(err(""), "Type a name first.");
        assert_eq!(err("   "), "Type a name first.");
        assert_eq!(err(&"x".repeat(MAX_NAME_CHARS + 1)), "At most 40 characters.");
        for bad in ["a.hs", "a/b", "a\tb", "tab\u{0}", "../x", "x!"] {
            assert_eq!(err(bad), "Use letters, digits, spaces, - and _ only.", "{bad:?}");
        }
        assert_eq!(err("CSV"), "You already have \u{201c}csv\u{201d}.");
        assert_eq!(err(" my json "), "You already have \u{201c}My JSON\u{201d}.");
    }

    #[test]
    fn the_list_is_capped() {
        let mut s = Store::default();
        for i in 0..MAX_GRAMMARS {
            assert_eq!(s.create(&format!("g{i}")), Ok(format!("g{i}")));
        }
        assert_eq!(
            s.create("one more"),
            Err("You have 20 grammars, the most kept: remove one first.".into())
        );
        assert_eq!(s.list.len(), MAX_GRAMMARS);
        assert!(s.remove("g3"));
        assert!(!s.remove("g3"));
        assert!(s.create("one more").is_ok());
        // A stored list over the cap reads its first 20, and is kept whole.
        let mut long: Vec<Mine> = (0..=MAX_GRAMMARS).map(|i| mine(&format!("g{i}"))).collect();
        let s = Store::read(Some(to_text(&long)));
        long.truncate(MAX_GRAMMARS);
        assert_eq!(s.list, long);
        assert!(s.bad().is_some() && s.to_write().is_none());
    }

    #[test]
    fn a_new_grammar_is_the_starter() {
        let mut s = Store::default();
        assert_eq!(s.create(" csv "), Ok("csv".into()));
        let m = s.find("csv").unwrap();
        assert_eq!(m.link, starter());
        assert!(m.link.src.starts_with("module UserParser (parser) where\n\nimport Text.Parsec\n"));
        assert!(m.link.src.contains("\nparser :: Parsec String () String\n"));
        assert_eq!(m.link.ex.len(), 1);
        assert_eq!(m.link.ex[0].text, "hello");
        // Within what a link carries, so it saves and reads back like the draft.
        assert_eq!(decode(&encode_draft(&m.link)), Ok(m.link.clone()));
    }

    #[test]
    fn the_list_round_trips_and_edits_are_saved() {
        let mut s = Store::default();
        s.create("csv").unwrap();
        s.create("ini").unwrap();
        let mut edited = starter();
        edited.src.push_str("-- edited\n");
        edited.ex.push(LinkExample { text: "a,b".into(), expect: LinkExpect::Parses });
        assert!(s.edited("csv", &edited));
        assert!(!s.edited("csv", &edited), "unchanged");
        assert!(!s.edited("nope", &edited));
        let text = s.to_write().unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["v"], 1);
        assert_eq!(v["list"][0]["name"], "csv");
        assert_eq!(decode(v["list"][0]["doc"].as_str().unwrap()), Ok(edited.clone()));
        let back = Store::read(Some(text));
        assert!(back.bad().is_none());
        assert_eq!(back.list, s.list);
        assert_eq!(back.find("csv").unwrap().link, edited);
        assert_eq!(Store::read(None).list, Vec::new());
        assert_eq!(to_text(&[]), r#"{"list":[],"v":1}"#);
    }

    #[test]
    fn a_stored_value_that_does_not_read_is_kept_not_written_over() {
        let good = to_text(&[mine("csv")]);
        let (_, whole) = from_text(&good);
        assert!(whole);
        let one_bad = good.replace(r#""list":["#, r#""list":[{"name":"broken","doc":"AAAA"},"#);
        let later = good.replace(r#""v":1"#, r#""v":2"#);
        let dup = to_text(&[mine("csv"), mine("CSV")]);
        let bad_name = to_text(&[mine("a/b")]);
        for text in ["not json", "[1]", "{}", r#"{"v":1}"#, r#"{"v":1,"list":"x"}"#, &later] {
            let mut s = Store::read(Some(text.to_owned()));
            assert_eq!((s.list.len(), s.bad()), (0, Some(text)), "{text}");
            // Nothing is written until it is kept elsewhere, even after an edit.
            s.create("new").unwrap();
            assert_eq!(s.to_write(), None);
            s.bad_kept();
            assert!(s.to_write().is_some_and(|t| t.contains("\"new\"")));
        }
        // The entries that read are shown; the whole value is still kept.
        for text in [one_bad, dup, bad_name.clone()] {
            let s = Store::read(Some(text.clone()));
            assert_eq!(s.bad(), Some(text.as_str()));
            assert!(s.to_write().is_none());
        }
        assert_eq!(Store::read(Some(to_text(&[mine("csv"), mine("CSV")]))).list, vec![mine("csv")]);
        assert_eq!(Store::read(Some(bad_name)).list, Vec::new());
        // The bad key keeps each once, as the draft's does.
        assert_eq!(permalink::keep_bad(Some("x"), &["x".into(), "y".into()]), "x\ny");
    }

    #[test]
    fn a_download_is_named_after_the_grammar() {
        assert_eq!(file_name("csv"), "csv.hs");
        assert_eq!(file_name("my csv v2"), "my-csv-v2.hs");
    }
}
