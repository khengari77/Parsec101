//! Fixed cases: everything we ship or test with must check clean (a false
//! alarm costs the user the long pause), and plainly broken code must not.

use parse_check::{Checker, Syntax, utf16_offset};

mod common;
use common::CORPUS;

#[test]
fn corpus_is_clean() {
    let mut c = Checker::new();
    for (name, src) in CORPUS {
        assert_eq!(c.check_fresh(src), Syntax::Clean, "{name} should check clean");
    }
}

#[test]
fn broken_code_is_not_clean() {
    let broken = [
        ("unclosed paren", "module M where\nx = (1 + 2\n"),
        ("extra paren", "module M where\nx = 1 + 2)\n"),
        ("unclosed list", "module M where\nxs = [1, 2\n"),
        ("missing right-hand side", "module M where\nx =\ny = 2\n"),
        ("dangling operator", "module M where\nx = 1 +\n"),
        ("half a do block", "module M where\np = do\n  x <- \n  return x\n"),
        ("unclosed string", "module M where\ns = \"abc\n"),
        ("bad import", "module M where\nimport\nx = 1\n"),
        ("case without alternatives arrow", "module M where\nf x = case x of\n  1 2\n"),
        ("mid-word typo in keyword position", "module M where\nf x = if x then 1\n"),
    ];
    let mut c = Checker::new();
    for (name, src) in broken {
        assert!(!c.check_fresh(src).is_clean(), "{name} should not check clean:\n{src}");
    }
}

#[test]
fn problems_point_at_the_break() {
    let mut c = Checker::new();
    let src = "module M where\nx = 1\ny = (2 +\nz = 3\n";
    match c.check_fresh(src) {
        Syntax::Errors(ps) => {
            assert!(!ps.is_empty());
            assert!(ps.iter().all(|p| p.row >= 2), "first problem should be on or after line 3: {ps:?}");
        }
        Syntax::Clean => panic!("should not be clean"),
    }
}

#[test]
fn incremental_check_follows_typing() {
    // Type the date grammar one character at a time with the incremental
    // checker and compare with a fresh parse every few characters.
    let src = CORPUS[0].1;
    let mut inc = Checker::new();
    let mut fresh = Checker::new();
    let mut typed = String::new();
    for (i, ch) in src.chars().enumerate() {
        typed.push(ch);
        let a = inc.check(&typed);
        if i % 7 == 0 {
            // Clean or not must agree; error spans may differ (see properties.rs).
            assert_eq!(a.is_clean(), fresh.check_fresh(&typed).is_clean(), "after {} chars", i + 1);
        }
    }
    assert_eq!(inc.check(&typed), Syntax::Clean);
}

#[test]
fn positions_in_utf16_skip_non_ascii_text() {
    // Review B of PR 16: tree-sitter counts bytes, a JavaScript editor counts
    // UTF-16 code units.
    let mut c = Checker::new();
    let src = "module M where\nx = \"مرحبا 🙂\" ++ ) ++ y\n";
    match c.check_fresh(src) {
        Syntax::Errors(ps) => {
            let p = ps.iter().find(|p| p.row == 1).expect("a problem on line 2");
            let utf16: Vec<u16> = src.encode_utf16().collect();
            assert_eq!(p.start_utf16, src[..p.start_byte].encode_utf16().count());
            assert!(p.column_utf16 < p.column, "the line has multi-byte characters before the problem");
            assert_eq!(
                String::from_utf16(&utf16[p.start_utf16 - p.column_utf16..p.start_utf16]).unwrap(),
                &src[p.start_byte - p.column..p.start_byte]
            );
        }
        Syntax::Clean => panic!("should not be clean"),
    }
    assert_eq!(utf16_offset("aé🙂b", 7), 4);
    assert_eq!(utf16_offset("é", 1), 1, "an offset inside a character counts the character it is in");
    assert_eq!(utf16_offset("ab", 99), 2);
}

#[test]
fn review_b_false_alarms_stay_documented() {
    // tree-sitter-haskell reads these valid Haskell 98 forms as quasiquotes,
    // so they check as errors. The scheduler only waits longer on them
    // (docs/edit-timing.md). If tree-sitter fixes this, move them to the
    // clean corpus.
    let mut c = Checker::new();
    for src in ["module M where\nf xs = [x|x<-xs]\n", "module M where\ng c = ['|', c]\n"] {
        assert!(!c.check_fresh(src).is_clean(), "now checks clean, move it to the corpus:\n{src}");
    }
}
