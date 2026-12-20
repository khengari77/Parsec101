//! A cheap syntax check of the user's Haskell module.
//!
//! This is a timing hint, not a gate. It tells the run scheduler whether the
//! module currently parses, so a code edit can run after a short pause when it
//! does and after a longer one when it doesn't. MicroHs stays the authority:
//! code that fails this check still runs after the longer pause, so the user
//! sees MicroHs's own error, and code that passes it can still fail to compile
//! or type-check.
//!
//! It uses tree-sitter-haskell, which parses a 150-line module in about a
//! millisecond and builds for `wasm32-unknown-unknown` with no JavaScript
//! imports (see `docs/edit-timing.md` for the build flags and sizes).

use tree_sitter::{InputEdit, Node, Parser, Point, Tree};

/// Where tree-sitter found a problem. Byte offsets into the source and
/// zero-based row and column (column in bytes), as tree-sitter reports them,
/// and the same places in UTF-16 code units, which is what a JavaScript
/// editor counts in. The two differ on any line with non-ASCII text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub start_byte: usize,
    pub end_byte: usize,
    pub row: usize,
    pub column: usize,
    pub start_utf16: usize,
    pub end_utf16: usize,
    pub column_utf16: usize,
    /// True when tree-sitter inserted a missing token (for example a `)`),
    /// false when it skipped text it could not parse.
    pub missing: bool,
}

/// The result of one check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Syntax {
    /// No error or missing nodes in the tree.
    Clean,
    /// At least one problem; the list is in source order and capped at
    /// [`MAX_PROBLEMS`] entries.
    Errors(Vec<Problem>),
}

impl Syntax {
    pub fn is_clean(&self) -> bool {
        matches!(self, Syntax::Clean)
    }
}

/// At most this many problems are collected; the scheduler only needs to know
/// that there is one, and the editor only shows a few hints.
pub const MAX_PROBLEMS: usize = 16;

/// Reusable checker. Keeps one tree-sitter parser and the last tree, so a
/// check after a small edit reparses only around the edit.
pub struct Checker {
    parser: Parser,
    last: Option<(String, Tree)>,
}

impl Default for Checker {
    fn default() -> Self {
        Self::new()
    }
}

impl Checker {
    pub fn new() -> Self {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_haskell::LANGUAGE.into())
            .expect("tree-sitter-haskell is compatible with this tree-sitter version");
        Checker { parser, last: None }
    }

    /// Report whether `source` has syntax errors. Reuses the previous tree:
    /// the edit from the previous source is found by comparing the two texts
    /// (common prefix and suffix), so callers don't need to track changes.
    ///
    /// In the property tests, clean-or-not has always matched a fresh parse,
    /// but on broken code the error spans can differ from a fresh parse's,
    /// since tree-sitter's error recovery depends on what it reuses.
    pub fn check(&mut self, source: &str) -> Syntax {
        let old = self.last.take().map(|(old_src, mut tree)| {
            tree.edit(&edit_between(&old_src, source));
            tree
        });
        self.finish(source, old.as_ref())
    }

    /// Same as [`Checker::check`] but parses from scratch. The tests use it as
    /// the reference for the incremental path.
    pub fn check_fresh(&mut self, source: &str) -> Syntax {
        self.last = None;
        self.finish(source, None)
    }

    fn finish(&mut self, source: &str, old: Option<&Tree>) -> Syntax {
        self.parser.reset();
        match self.parser.parse(source, old) {
            Some(tree) => {
                let s = syntax_of(&tree, source);
                self.last = Some((source.to_owned(), tree));
                s
            }
            // Only happens if parsing is cancelled or times out, which we
            // never ask for. Report it as an error with no location, which
            // the scheduler treats as "wait longer".
            None => Syntax::Errors(Vec::new()),
        }
    }

    /// S-expression of the last tree, for tests that compare the
    /// incremental and fresh parses node for node.
    pub fn last_sexp(&self) -> Option<String> {
        self.last.as_ref().map(|(_, t)| t.root_node().to_sexp())
    }
}

/// The single edit that turns `old` into `new`: everything between the
/// longest common prefix and the longest common suffix that doesn't overlap
/// it, cut on character boundaries.
pub fn edit_between(old: &str, new: &str) -> InputEdit {
    let ob = old.as_bytes();
    let nb = new.as_bytes();
    let mut p = ob.iter().zip(nb).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(p) || !new.is_char_boundary(p) {
        p -= 1;
    }
    let max_s = ob.len().min(nb.len()) - p;
    let mut s = ob.iter().rev().zip(nb.iter().rev()).take(max_s).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(ob.len() - s) || !new.is_char_boundary(nb.len() - s) {
        s -= 1;
    }
    InputEdit {
        start_byte: p,
        old_end_byte: ob.len() - s,
        new_end_byte: nb.len() - s,
        start_position: point_at(old, p),
        old_end_position: point_at(old, ob.len() - s),
        new_end_position: point_at(new, nb.len() - s),
    }
}

/// Row and byte column of byte offset `at`, as tree-sitter counts them.
fn point_at(text: &str, at: usize) -> Point {
    let before = &text.as_bytes()[..at];
    let row = before.iter().filter(|&&b| b == b'\n').count();
    let column = at - before.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    Point { row, column }
}

fn syntax_of(tree: &Tree, source: &str) -> Syntax {
    let root = tree.root_node();
    if !root.has_error() {
        return Syntax::Clean;
    }
    let mut problems = Vec::new();
    collect(root, &mut problems);
    for p in &mut problems {
        p.start_utf16 = utf16_offset(source, p.start_byte);
        p.end_utf16 = utf16_offset(source, p.end_byte);
        p.column_utf16 = p.start_utf16 - utf16_offset(source, p.start_byte - p.column);
    }
    Syntax::Errors(problems)
}

/// The UTF-16 offset of byte offset `byte` in `text`: the code units of every
/// character that starts before `byte`. Never panics, even for an offset
/// inside a character or past the end.
pub fn utf16_offset(text: &str, byte: usize) -> usize {
    text.char_indices().take_while(|(i, _)| *i < byte).map(|(_, c)| c.len_utf16()).sum()
}

fn collect(node: Node, out: &mut Vec<Problem>) {
    if out.len() >= MAX_PROBLEMS {
        return;
    }
    if node.is_error() || node.is_missing() {
        let p = node.start_position();
        out.push(Problem {
            start_byte: node.start_byte(),
            end_byte: node.end_byte(),
            row: p.row,
            column: p.column,
            // Filled in by `syntax_of`, which has the source.
            start_utf16: 0,
            end_utf16: 0,
            column_utf16: 0,
            missing: node.is_missing(),
        });
        // An ERROR node's children are the text it skipped; reporting them
        // too would only repeat the same place.
        return;
    }
    if !node.has_error() {
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect(child, out);
    }
}

/// C ABI for timing the wasm build from Node. `p101_check` returns 0 when
/// clean, 1 when not, and 2 when the input isn't UTF-8 (then nothing is
/// checked and the cached tree is kept). `p101_alloc` and `p101_free` manage
/// the input buffer.
#[cfg(feature = "ffi")]
pub mod ffi {
    use super::Checker;
    use std::cell::RefCell;

    thread_local! {
        static CHECKER: RefCell<Checker> = RefCell::new(Checker::new());
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn p101_alloc(len: usize) -> *mut u8 {
        let mut v = std::mem::ManuallyDrop::new(Vec::<u8>::with_capacity(len.max(1)));
        v.as_mut_ptr()
    }

    /// # Safety
    /// `ptr` must come from `p101_alloc(len)` and not be freed twice.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn p101_free(ptr: *mut u8, len: usize) {
        // SAFETY: the caller passes back a pointer from `p101_alloc(len)`, whose
        // Vec had capacity `len.max(1)`, and frees it once.
        drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
    }

    /// # Safety
    /// `ptr` must point to `len` readable bytes. Text that isn't UTF-8 returns 2.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn p101_check(ptr: *const u8, len: usize) -> u32 {
        // SAFETY: the caller guarantees `ptr` points to `len` readable bytes.
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
        // Invalid input is reported, not checked as an empty module: that
        // would answer "clean" and throw away the cached tree.
        let Ok(src) = std::str::from_utf8(bytes) else { return 2 };
        CHECKER.with(|c| u32::from(!c.borrow_mut().check(src).is_clean()))
    }
}
