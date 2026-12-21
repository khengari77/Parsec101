//! What the editor bridge takes: marks and diagnostics, as plain data.
//!
//! Every offset here is in **UTF-16 code units**, CodeMirror's unit. The
//! trace counts code points: convert with `derive::cp_to_utf16` before
//! building these (ui/CONTRACT.md, "Offsets"). The exception is
//! [`EditorDiagnostic::at_line`], whose column counts code points; the JS
//! bridge converts it.

use serde::Serialize;
use std::collections::BTreeMap;

/// A decorated range, `[from, to)` in UTF-16. Empty ranges are skipped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Mark {
    /// Start, UTF-16.
    pub from: usize,
    /// End, UTF-16.
    pub to: usize,
    /// CSS classes, space separated (`p101-span is-selected`).
    pub class: String,
    /// Extra attributes on the mark's element (`data-depth`, `title`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub attrs: BTreeMap<String, String>,
}

impl Mark {
    /// A mark with classes and no attributes.
    #[must_use]
    pub fn new(from: usize, to: usize, class: impl Into<String>) -> Self {
        Self { from, to, class: class.into(), attrs: BTreeMap::new() }
    }

    /// Adds an attribute.
    #[must_use]
    pub fn attr(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.attrs.insert(name.into(), value.into());
        self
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
