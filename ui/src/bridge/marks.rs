//! What the editor bridge takes: marks and diagnostics, as plain data.
//!
//! Every offset here is in **UTF-16 code units**, CodeMirror's unit. The
//! trace counts code points: convert with `derive::cp_to_utf16` before
//! building these (ui/CONTRACT.md, "Offsets"). The exception is
//! [`EditorDiagnostic::at_line`], whose column counts code points; the JS
//! bridge converts it.

use serde::Serialize;
use std::borrow::Cow;

/// Text of a mark: most of it the same in every mark (`p101-span`,
/// `data-depth`'s values), so borrowed, not allocated per mark.
pub type Text = Cow<'static, str>;

/// A decorated range, `[from, to)` in UTF-16. Empty ranges are skipped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// Start, UTF-16.
    pub from: usize,
    /// End, UTF-16.
    pub to: usize,
    /// CSS classes, space separated (`p101-span is-selected`).
    pub class: Text,
    /// Extra attributes on the mark's element (`data-depth`, `title`).
    pub attrs: Attrs,
}

/// A mark's attributes, in the order added. A long trace has tens of
/// thousands of marks with four each: a map, with a key allocated per
/// entry, cost more than the marks themselves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attrs(Vec<(&'static str, Text)>);

impl Attrs {
    /// Attribute `name`'s value.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| *k == name).map(|(_, v)| &**v)
    }

    /// How many there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Each `(name, value)`.
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.0.iter().map(|(k, v)| (*k, &**v))
    }
}

impl std::ops::Index<&str> for Attrs {
    type Output = str;

    fn index(&self, name: &str) -> &str {
        self.get(name).unwrap_or_else(|| panic!("no attribute {name}"))
    }
}

impl Mark {
    /// A mark with classes and no attributes.
    #[must_use]
    pub fn new(from: usize, to: usize, class: impl Into<Text>) -> Self {
        Self { from, to, class: class.into(), attrs: Attrs::default() }
    }

    /// Adds an attribute, or sets it again.
    #[must_use]
    pub fn attr(mut self, name: &'static str, value: impl Into<Text>) -> Self {
        let value = value.into();
        match self.attrs.0.iter_mut().find(|(k, _)| *k == name) {
            Some((_, v)) => *v = value,
            None => self.attrs.0.push((name, value)),
        }
        self
    }
}

/// Marks as `codemirror.js` unpacks them, without JSON: per mark, `from`,
/// `to`, the number of attributes and the UTF-16 length of each of its
/// strings (the class, then each attribute's name and value) in the
/// numbers; the strings themselves one after another in the text.
#[must_use]
pub fn pack(marks: &[Mark]) -> (Vec<u32>, String) {
    let mut nums = Vec::with_capacity(marks.len() * 12);
    let mut text = String::new();
    let num = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    for m in marks {
        nums.extend([num(m.from), num(m.to), num(m.attrs.len())]);
        let strings = std::iter::once(&*m.class).chain(m.attrs.iter().flat_map(|(k, v)| [k, v]));
        for s in strings {
            nums.push(num(s.encode_utf16().count()));
            text.push_str(s);
        }
    }
    (nums, text)
}

/// What the editor draws for its two layers of marks, as `codemirror.js`
/// (`buildMarks`) combines them: `spans` sorted by `from`; a mark of `top`
/// with the `data-span` of one of them in its place; the rest of `top` by
/// `from`, after the span marks that start where it does. The result is the
/// order a stable sort by `from` gives one list of all the marks.
#[must_use]
pub fn combine(spans: &[Mark], top: &[Mark]) -> Vec<Mark> {
    let key = |m: &Mark| m.attrs.get("data-span").map(str::to_owned);
    let mut base = spans.to_vec();
    base.sort_by_key(|m| m.from);
    let keys: std::collections::HashSet<String> = base.iter().filter_map(key).collect();
    let (instead, mut extra): (Vec<&Mark>, Vec<&Mark>) =
        top.iter().partition(|m| key(m).is_some_and(|k| keys.contains(&k)));
    extra.sort_by_key(|m| m.from);
    let mut out = Vec::with_capacity(base.len() + extra.len());
    let mut extra = extra.into_iter().peekable();
    for s in base {
        while let Some(e) = extra.next_if(|e| e.from < s.from) {
            out.push(e.clone());
        }
        let k = key(&s);
        out.push(instead.iter().find(|t| key(t) == k).map_or(s, |t| (*t).clone()));
    }
    out.extend(extra.cloned());
    out
}

/// The text the editor last reported, so that `CodeEditor` doesn't hand it
/// straight back: the editor has it already, and `set_text` would copy the
/// whole text to JS and back to compare it, on every keystroke.
#[derive(Debug, Default)]
pub struct Echo(Option<String>);

impl Echo {
    /// The editor reported `text`.
    pub fn heard(&mut self, text: &str) {
        self.0 = Some(text.to_owned());
    }

    /// Whether the text signal holding `text` only echoes the editor's last
    /// report. Once per report: after it, or when something else set the
    /// signal, the editor must be told.
    pub fn is_echo(&mut self, text: &str) -> bool {
        self.0.take().is_some_and(|heard| heard == text)
    }
}

/// How bad a diagnostic is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// An error (the default).
    #[default]
    Error,
    /// A warning.
    Warning,
    /// Information.
    Info,
}

/// A lint diagnostic: underlined in the text, a marker in the gutter, the
/// message on hover.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EditorDiagnostic {
    /// Start, UTF-16; or `None` to place it by `line` and `column`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<usize>,
    /// End, UTF-16.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<usize>,
    /// The line, from 1 (with `from` unset).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// The column, from 1, in code points (with `from` unset).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    /// How bad.
    pub severity: Severity,
    /// What to show.
    pub message: String,
}

impl EditorDiagnostic {
    /// An error over `[from, to)`, UTF-16.
    #[must_use]
    pub fn range(from: usize, to: usize, message: impl Into<String>) -> Self {
        Self {
            from: Some(from),
            to: Some(to),
            line: None,
            column: None,
            severity: Severity::Error,
            message: message.into(),
        }
    }

    /// An error at a compiler position: line from 1, column from 1 in code
    /// points (MicroHs's diagnostics). No line: the first line. No column:
    /// the whole line.
    #[must_use]
    pub fn at_line(line: Option<u32>, column: Option<u32>, message: impl Into<String>) -> Self {
        Self { from: None, to: None, line, column, severity: Severity::Error, message: message.into() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `unpack` in codemirror.js, over UTF-16 as JS strings are.
    fn unpack(nums: &[u32], text: &str) -> Vec<Mark> {
        let text: Vec<u16> = text.encode_utf16().collect();
        let (mut i, mut at) = (0, 0);
        let mut str = |i: &mut usize| {
            let n = nums[*i] as usize;
            *i += 1;
            at += n;
            String::from_utf16(&text[at - n..at]).unwrap()
        };
        let mut out = Vec::new();
        while i < nums.len() {
            let (from, to, n) = (nums[i] as usize, nums[i + 1] as usize, nums[i + 2]);
            i += 3;
            let mut m = Mark::new(from, to, str(&mut i));
            for _ in 0..n {
                let k = str(&mut i).leak();
                let v = str(&mut i);
                m = m.attr(k, v);
            }
            out.push(m);
        }
        out
    }

    #[test]
    fn the_editors_own_text_is_not_sent_back() {
        let mut echo = Echo::default();
        // Text set elsewhere goes to the editor.
        assert!(!echo.is_echo("a"));
        echo.heard("ab");
        assert!(echo.is_echo("ab"));
        // Only once: the same text set again later is someone else's.
        assert!(!echo.is_echo("ab"));
        // Set elsewhere between the report and the effect.
        echo.heard("abc");
        assert!(!echo.is_echo("x"));
        assert!(!echo.is_echo("abc"));
    }

    #[test]
    fn packed_marks_unpack_to_themselves() {
        let marks = vec![
            Mark::new(0, 3, "p101-span is-selected")
                .attr("data-span", "0")
                .attr("data-label", "emoji 🙂 «ü»")
                .attr("data-range", "0\u{2013}3"),
            Mark::new(2, 2, ""),
            Mark::new(5, 9, "p101-hover-range").attr("title", ""),
        ];
        let (nums, text) = pack(&marks);
        assert_eq!(unpack(&nums, &text), marks);
        // Lengths count UTF-16 units, as JS slices: the emoji is two.
        assert_eq!(nums[3..8], [21, 9, 1, 10, 12]);
        assert_eq!(pack(&[]), (Vec::new(), String::new()));
    }

    #[test]
    fn a_picked_mark_takes_its_span_marks_place_and_the_rest_follow_equal_starts() {
        let span = |from, to, key: &str, class: &str| {
            Mark::new(from, to, class.to_string()).attr("data-span", key.to_string())
        };
        let spans =
            [span(4, 6, "2", "p101-span"), span(0, 9, "0", "p101-span"), span(4, 5, "1", "p101-span")];
        let top = [
            Mark::new(4, 9, "p101-debug-progress"),
            span(4, 5, "1", "p101-span is-hovered"),
            span(4, 4, "7", "p101-span is-selected"),
            Mark::new(1, 2, "p101-hover-range"),
        ];
        let got: Vec<(usize, String)> =
            combine(&spans, &top).into_iter().map(|m| (m.from, m.class.into_owned())).collect();
        let want = [
            (0, "p101-span"),
            (1, "p101-hover-range"),
            (4, "p101-span"),
            (4, "p101-span is-hovered"),
            (4, "p101-debug-progress"),
            (4, "p101-span is-selected"),
        ];
        assert_eq!(got, want.map(|(f, c)| (f, c.to_string())));
    }
}
