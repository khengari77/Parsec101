//! QuickCheck properties of the parse check.
//!
//! Set P101_QC_SCALE to multiply every property's case count (for example
//! `P101_QC_SCALE=5 cargo test -p parse-check --release`), P101_QC_SEED to replay a
//! seed, or QUICKCHECK_TESTS to run a fixed number of cases.

mod common;

use common::CORPUS;
use parse_check::{Checker, Syntax, edit_between};
use quickcheck::{Arbitrary, Gen, QuickCheck, TestResult};
use tree_sitter::{Node, Parser};

/// Case count: `QUICKCHECK_TESTS` if set, otherwise the property's default
/// times `P101_QC_SCALE` (CI's weekly run sets 5).
fn tests(default: u64) -> u64 {
    let env = |name: &str| std::env::var(name).ok().and_then(|s| s.parse::<u64>().ok());
    env("QUICKCHECK_TESTS").unwrap_or_else(|| default * env("P101_QC_SCALE").unwrap_or(1).max(1))
}

/// A runner for `tests` passing cases, seeded from `P101_QC_SEED` when set
/// (CI's fixed seed, so a re-run gives the same result), otherwise from a
/// random seed. The seed is printed, so a failure can be replayed with
/// `P101_QC_SEED=<seed>`. `max_tests` is raised with `tests`: quickcheck fixes
/// it at 10,000 in `QuickCheck::new`, which would silently cap a larger count.
fn qc(size: usize, tests: u64) -> QuickCheck {
    use std::hash::{BuildHasher, RandomState};
    let seed = std::env::var("P101_QC_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| RandomState::new().hash_one(0u8));
    eprintln!("P101_QC_SEED={seed}");
    QuickCheck::new()
        .rng(Gen::from_size_and_seed(size, seed))
        .tests(tests)
        .max_tests(tests.saturating_mul(10))
}

/// Text that is likely to matter to a Haskell parser: brackets, layout,
/// keywords, operators, literals, comment openers, and non-ASCII text.
const PIECES: &[&str] = &[
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    " ",
    "\n",
    "\n  ",
    "\n    ",
    "\t",
    "do",
    "where",
    "let",
    "in",
    "case",
    "of",
    "if",
    "then",
    "else",
    "=",
    "<-",
    "->",
    "<|>",
    "<$>",
    "::",
    "|",
    ",",
    ";",
    "`",
    "\\",
    "x",
    "parser",
    "'a'",
    "'('",
    "\"s\"",
    "\"(\"",
    "--",
    "-- )",
    "{-",
    "-}",
    "{-# ",
    " #-}",
    "0x1F",
    "1.5e3",
    "مرحبا",
    "🙂",
    "é",
    "\u{200f}",
    "import ",
    "module ",
    "data ",
    "M.",
];

/// One edit: delete `del` characters at `pos` (taken modulo the text
/// length) and insert one of `PIECES`.
#[derive(Clone, Debug)]
struct Edit {
    pos: usize,
    del: usize,
    piece: usize,
}

impl Arbitrary for Edit {
    fn arbitrary(g: &mut Gen) -> Self {
        Edit {
            pos: usize::arbitrary(g),
            del: *g.choose(&[0, 0, 0, 1, 1, 2, 5, 20]).unwrap(),
            piece: usize::arbitrary(g) % (PIECES.len() + 3),
        }
    }

    fn shrink(&self) -> Box<dyn Iterator<Item = Self>> {
        let e = self.clone();
        let smaller = (e.del > 0).then(|| Edit { del: 0, ..e.clone() });
        Box::new(smaller.into_iter())
    }
}

/// Apply an edit on character boundaries. Indexes past `PIECES` mean "delete
/// only".
fn apply(text: &str, e: &Edit) -> String {
    let chars: Vec<char> = text.chars().collect();
    let pos = if chars.is_empty() { 0 } else { e.pos % (chars.len() + 1) };
    let end = (pos + e.del).min(chars.len());
    let mut out: String = chars[..pos].iter().collect();
    if let Some(p) = PIECES.get(e.piece) {
        out.push_str(p);
    }
    out.extend(&chars[end..]);
    out
}

/// The incremental check agrees with a fresh parse after every edit in a
/// random sequence on whether the module is clean, and on clean code it
/// builds exactly the same tree. So reusing the old tree never changes when
/// a run starts.
///
/// On broken code the two can mark different error spans: tree-sitter's
/// error recovery depends on which subtrees it reuses. QuickCheck found this
/// in heavily edited modules (both said "errors", with different spans), so
/// the spans are only hints for the editor, never compared here.
#[test]
fn incremental_matches_fresh() {
    fn prop(file: usize, edits: Vec<Edit>) -> TestResult {
        let mut text = CORPUS[file % CORPUS.len()].1.to_string();
        let mut inc = Checker::new();
        let mut fresh = Checker::new();
        inc.check(&text);
        for (i, e) in edits.iter().enumerate() {
            text = apply(&text, e);
            let a = inc.check(&text);
            let b = fresh.check_fresh(&text);
            if a.is_clean() != b.is_clean() {
                return TestResult::error(format!(
                    "after edit {i} {e:?}: incremental clean = {}, fresh clean = {}",
                    a.is_clean(),
                    b.is_clean()
                ));
            }
            if a.is_clean() && inc.last_sexp() != fresh.last_sexp() {
                return TestResult::error(format!("after edit {i} {e:?}: clean, but the trees differ"));
            }
        }
        TestResult::passed()
    }
    qc(40, tests(300)).quickcheck(prop as fn(usize, Vec<Edit>) -> TestResult);
}

/// Delete a stretch of a clean module and type it back one character at a
/// time: the incremental check ends clean with exactly the fresh tree, and
/// says clean whenever a fresh parse does along the way.
#[test]
fn retyping_returns_to_the_clean_tree() {
    fn prop(file: usize, start: usize, len: u8) -> TestResult {
        let src = CORPUS[file % CORPUS.len()].1;
        let chars: Vec<char> = src.chars().collect();
        let start = start % chars.len();
        let end = (start + 1 + len as usize % 80).min(chars.len());
        let before: String = chars[..start].iter().collect();
        let after: String = chars[end..].iter().collect();
        let mut inc = Checker::new();
        let mut fresh = Checker::new();
        inc.check(src);
        let mut typed = String::new();
        for ch in std::iter::once(None).chain(chars[start..end].iter().map(Some)) {
            if let Some(c) = ch {
                typed.push(*c);
            }
            let text = format!("{before}{typed}{after}");
            if inc.check(&text).is_clean() != fresh.check_fresh(&text).is_clean() {
                return TestResult::error(format!("disagree after typing {typed:?}"));
            }
        }
        TestResult::from_bool(
            inc.check(src).is_clean()
                && inc.last_sexp() == fresh.check_fresh(src).is_clean().then(|| fresh.last_sexp()).flatten(),
        )
    }
    qc(100, tests(300)).quickcheck(prop as fn(usize, usize, u8) -> TestResult);
}

/// Leaf tokens of `src` that are real syntax: not inside a comment, a pragma
/// or a literal.
fn syntax_leaves(src: &str) -> Vec<(usize, usize, String)> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_haskell::LANGUAGE.into()).unwrap();
    let tree = parser.parse(src, None).unwrap();
    let mut out = Vec::new();
    fn walk(n: Node, out: &mut Vec<(usize, usize, String)>) {
        if matches!(n.kind(), "comment" | "haddock" | "pragma" | "string" | "char" | "quasiquote") {
            return;
        }
        if n.child_count() == 0 {
            if n.end_byte() > n.start_byte() {
                out.push((n.start_byte(), n.end_byte(), n.kind().to_string()));
            }
            return;
        }
        let mut c = n.walk();
        for ch in n.children(&mut c) {
            walk(ch, out);
        }
    }
    walk(tree.root_node(), &mut out);
    out
}

/// Removing any closing bracket that is real syntax makes the module fail
/// the check. Missing brackets are the commonest unfinished state.
#[test]
fn dropping_a_closing_bracket_is_caught() {
    fn prop(file: usize, pick: usize) -> TestResult {
        let src = CORPUS[file % CORPUS.len()].1;
        let closers: Vec<_> =
            syntax_leaves(src).into_iter().filter(|(_, _, k)| k == ")" || k == "]").collect();
        if closers.is_empty() {
            return TestResult::discard();
        }
        let (s, e, _) = &closers[pick % closers.len()];
        let broken = format!("{}{}", &src[..*s], &src[*e..]);
        TestResult::from_bool(!Checker::new().check_fresh(&broken).is_clean())
    }
    qc(100, tests(500)).quickcheck(prop as fn(usize, usize) -> TestResult);
}

/// Inserting an opening bracket before any token that is real syntax makes
/// the module fail the check.
#[test]
fn inserting_an_open_bracket_is_caught() {
    fn prop(file: usize, pick: usize, square: bool) -> TestResult {
        let src = CORPUS[file % CORPUS.len()].1;
        let leaves = syntax_leaves(src);
        if leaves.is_empty() {
            return TestResult::discard();
        }
        let (s, _, _) = &leaves[pick % leaves.len()];
        let broken = format!("{}{}{}", &src[..*s], if square { "[" } else { "(" }, &src[*s..]);
        TestResult::from_bool(!Checker::new().check_fresh(&broken).is_clean())
    }
    qc(100, tests(500)).quickcheck(prop as fn(usize, usize, bool) -> TestResult);
}

/// Any text, however odd, gets an answer, the same answer twice, and the
/// same answer whether or not it follows another module.
#[test]
fn any_text_gets_a_stable_answer() {
    fn prop(file: usize, s: String) -> bool {
        let mut a = Checker::new();
        let mut b = Checker::new();
        b.check(CORPUS[file % CORPUS.len()].1);
        let r1 = a.check_fresh(&s);
        let r2 = a.check_fresh(&s);
        let r3 = b.check(&s);
        r1 == r2 && r1 == r3 && a.last_sexp() == b.last_sexp()
    }
    qc(100, tests(1000)).quickcheck(prop as fn(usize, String) -> bool);
}

/// Every reported problem lies inside the text, and a clean answer means no
/// problems were found.
#[test]
fn problems_are_inside_the_text() {
    fn prop(file: usize, edits: Vec<Edit>) -> bool {
        let mut text = CORPUS[file % CORPUS.len()].1.to_string();
        for e in &edits {
            text = apply(&text, e);
        }
        match Checker::new().check_fresh(&text) {
            Syntax::Clean => true,
            Syntax::Errors(ps) => ps.iter().all(|p| {
                let line_start = p.start_byte - p.column;
                p.start_byte <= p.end_byte
                    && p.end_byte <= text.len()
                    && text.is_char_boundary(p.start_byte)
                    && text.is_char_boundary(p.end_byte)
                    && p.row <= text.matches('\n').count()
                    && p.start_utf16 == text[..p.start_byte].encode_utf16().count()
                    && p.end_utf16 == text[..p.end_byte].encode_utf16().count()
                    && p.column_utf16 == text[line_start..p.start_byte].encode_utf16().count()
            }),
        }
    }
    qc(100, tests(300)).quickcheck(prop as fn(usize, Vec<Edit>) -> bool);
}

/// The edit found between two texts rebuilds the new text from the old one,
/// keeps the longest common prefix, and gives positions that match the
/// byte offsets.
#[test]
fn edit_between_rebuilds_the_new_text() {
    fn check(old: &str, new: &str) -> bool {
        let e = edit_between(old, new);
        let rebuilt = format!(
            "{}{}{}",
            &old[..e.start_byte],
            &new[e.start_byte..e.new_end_byte],
            &old[e.old_end_byte..]
        );
        let prefix_is_maximal = e.start_byte == old.len().min(new.len())
            || e.start_byte == e.old_end_byte && e.start_byte == e.new_end_byte
            || old[e.start_byte..].chars().next() != new[e.start_byte..].chars().next();
        let row = |t: &str, at: usize| t[..at].matches('\n').count();
        rebuilt == new
            && e.start_byte <= e.old_end_byte
            && e.start_byte <= e.new_end_byte
            && prefix_is_maximal
            && e.start_position.row == row(old, e.start_byte)
            && e.old_end_position.row == row(old, e.old_end_byte)
            && e.new_end_position.row == row(new, e.new_end_byte)
    }
    fn random_pair(old: String, new: String) -> bool {
        check(&old, &new)
    }
    fn edited_pair(file: usize, edits: Vec<Edit>) -> bool {
        let old = CORPUS[file % CORPUS.len()].1;
        let mut new = old.to_string();
        for e in &edits {
            new = apply(&new, e);
        }
        check(old, &new)
    }
    qc(100, tests(2000)).quickcheck(random_pair as fn(String, String) -> bool);
    qc(100, tests(1000)).quickcheck(edited_pair as fn(usize, Vec<Edit>) -> bool);
}
