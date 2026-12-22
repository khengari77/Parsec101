//! "Export Main.hs": the user's module turned into a standalone program
//! that GHC builds against the parsec that ships with it (`ghc Main.hs`),
//! running `parser` over the examples with parsec's own `parse`.
//!
//! The module header becomes `module Main (main) where`, a qualified
//! import of `Text.Parsec` is added (so the user's imports are untouched),
//! and `main` with the examples is appended.

use crate::permalink::{LinkExample, LinkExpect};

/// The qualifier of the added import; unlikely to clash with the user's names.
const QUAL: &str = "P101Parsec";
/// The same for `System.IO`.
const IO: &str = "P101IO";

/// [`main_hs_as`], saved as `Main.hs`.
#[cfg(test)]
#[must_use]
pub fn main_hs(source: &str, examples: &[LinkExample]) -> String {
    main_hs_as(source, examples, "Main.hs")
}

/// The standalone module for this source and these examples, to be saved as
/// `file` (`Main.hs`, or `csv.hs`): its comment says how to build that.
#[must_use]
pub fn main_hs_as(source: &str, examples: &[LinkExample], file: &str) -> String {
    let header = format!(
        "module Main (main) where\n\nimport qualified Text.Parsec as {QUAL}\nimport qualified System.IO as {IO}\n"
    );
    let mut out = match module_header(source) {
        Some((start, end)) => {
            let rest = source[end..].strip_prefix('\n').unwrap_or(&source[end..]);
            format!("{}{header}{rest}", &source[..start])
        }
        None => {
            let at = body_start(source);
            format!("{}{header}\n{}", &source[..at], &source[at..])
        }
    };
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&driver(examples, file));
    out
}

/// The byte range of `module … where`, when the source has one.
fn module_header(source: &str) -> Option<(usize, usize)> {
    let mut offset = 0;
    let mut start = None;
    for line in source.split_inclusive('\n') {
        if line.starts_with("module") && line[6..].starts_with(|c: char| c.is_whitespace()) {
            start = Some(offset);
            break;
        }
        offset += line.len();
    }
    let start = start?;
    // The first `where` as a whole word after `module`. Export lists hold
    // names and parentheses only, so a plain scan is enough.
    let bytes = source.as_bytes();
    let mut i = start + 6;
    while let Some(found) = source[i..].find("where") {
        let at = i + found;
        let end = at + 5;
        let before_ok = at == 0 || !is_ident(bytes[at - 1]);
        let after_ok = end == bytes.len() || !is_ident(bytes[end]);
        if before_ok && after_ok {
            return Some((start, end));
        }
        i = end;
    }
    None
}

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'\''
}

/// Where a module without a header starts: after the leading pragmas,
/// comments and blank lines.
fn body_start(source: &str) -> usize {
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let t = line.trim();
        if !(t.is_empty() || t.starts_with("--") || t.starts_with("{-#")) {
            break;
        }
        offset += line.len();
    }
    offset
}

/// The appended `main`.
fn driver(examples: &[LinkExample], file: &str) -> String {
    let program = file.strip_suffix(".hs").unwrap_or(file);
    let mut s = format!(
        "\n-- Added by Parsec101's export: runs `parser` on each example with\n\
         -- parsec's own `parse` and prints the result. Build and run with\n\
         --   ghc {file} && ./{program}\n\
         -- (parsec ships with GHC), or: runghc {file}\n\
         main :: IO ()\n\
         main = do\n\
         \x20 -- UTF-8 whatever the locale; what UTF-8 can't hold (a lone\n\
         \x20 -- surrogate) prints as '?' instead of stopping the program.\n\
         \x20 enc <- P101IO.mkTextEncoding \"UTF-8//TRANSLIT\"\n\
         \x20 P101IO.hSetEncoding P101IO.stdout enc\n\
         \x20 mapM_ p101Run (zip [1 :: Int ..] p101Examples)\n\
         \n\
         p101Examples :: [String]\n\
         p101Examples =\n",
    );
    if examples.is_empty() {
        s.push_str("  []\n");
    }
    for (i, e) in examples.iter().enumerate() {
        s.push_str(if i == 0 { "  [ " } else { "  , " });
        s.push_str(&haskell_string(&e.text));
        match &e.expect {
            LinkExpect::None => {}
            LinkExpect::Parses => s.push_str("  -- should parse"),
            LinkExpect::Fails => s.push_str("  -- should fail"),
            LinkExpect::Shows(v) => {
                s.push_str("  -- should show ");
                s.push_str(&v.replace('\n', " "));
            }
        }
        s.push('\n');
    }
    if !examples.is_empty() {
        s.push_str("  ]\n");
    }
    s.push_str(&format!(
        "\n\
         p101Run :: (Int, String) -> IO ()\n\
         p101Run (n, input) = do\n\
         \x20 putStrLn (\"example \" ++ show n ++ \": \" ++ show input)\n\
         \x20 case {QUAL}.parse parser (\"example \" ++ show n) input of\n\
         \x20   Left err -> mapM_ (putStrLn . (\"  \" ++)) (lines (\"error: \" ++ show err))\n\
         \x20   Right v -> putStrLn (\"  value: \" ++ show v)\n"
    ));
    s
}

/// A Haskell string literal for `text`. Printable ASCII and letters stay
/// as they are; everything else is a numeric escape, which any GHC reads
/// whatever its Unicode tables (a digit after one is kept apart by `\&`).
#[must_use]
pub fn haskell_string(text: &str) -> String {
    let mut s = String::with_capacity(text.len() + 2);
    s.push('"');
    let mut numeric = false;
    for c in text.chars() {
        if numeric && c.is_ascii_digit() {
            s.push_str("\\&");
        }
        numeric = false;
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\t' => s.push_str("\\t"),
            '\r' => s.push_str("\\r"),
            ' '..='~' => s.push(c),
            c if !c.is_ascii() && c.is_alphanumeric() => s.push(c),
            c => {
                s.push_str(&format!("\\{}", u32::from(c)));
                numeric = true;
            }
        }
    }
    s.push('"');
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::gallery::GRAMMARS;

    fn ex(texts: &[&str]) -> Vec<LinkExample> {
        texts.iter().map(|t| LinkExample { text: (*t).to_owned(), expect: LinkExpect::None }).collect()
    }

    #[test]
    fn escapes_strings_for_haskell() {
        assert_eq!(haskell_string("ab \"c\" \\"), r#""ab \"c\" \\""#);
        assert_eq!(haskell_string("a\nb\t"), r#""a\nb\t""#);
        assert_eq!(haskell_string("\u{0}1"), r#""\0\&1""#);
        assert_eq!(haskell_string("\u{0}x"), r#""\0x""#);
        assert_eq!(haskell_string("سلام"), "\"سلام\"");
        assert_eq!(haskell_string("😀7"), r#""\128512\&7""#);
    }

    #[test]
    fn replaces_the_header() {
        let src = "{-# LANGUAGE Foo #-}\n-- module Fake where\nmodule UserParser\n  ( parser\n  ) where\n\nimport Text.Parsec\n";
        let out = main_hs(src, &ex(&["1"]));
        assert!(out.starts_with("{-# LANGUAGE Foo #-}\n-- module Fake where\nmodule Main (main) where\n\nimport qualified Text.Parsec as P101Parsec\nimport qualified System.IO as P101IO\n\nimport Text.Parsec\n"), "{out}");
        assert!(out.contains("  [ \"1\"\n  ]\n"));
        assert!(!out.contains("UserParser"));
    }

    #[test]
    fn says_how_to_build_the_file_it_is_saved_as() {
        let out = main_hs("parser = digit", &[]);
        assert!(
            out.contains("--   ghc Main.hs && ./Main\n-- (parsec ships with GHC), or: runghc Main.hs\n"),
            "{out}"
        );
        let out = main_hs_as("parser = digit", &[], "my-csv.hs");
        assert!(
            out.contains(
                "--   ghc my-csv.hs && ./my-csv\n-- (parsec ships with GHC), or: runghc my-csv.hs\n"
            ),
            "{out}"
        );
    }

    #[test]
    fn adds_a_header_when_there_is_none() {
        let out = main_hs("{-# LANGUAGE Foo #-}\nimport Text.Parsec\nparser = digit", &[]);
        assert!(out.starts_with("{-# LANGUAGE Foo #-}\nmodule Main (main) where\n\nimport qualified Text.Parsec as P101Parsec\nimport qualified System.IO as P101IO\n\nimport Text.Parsec\nparser = digit\n"), "{out}");
        assert!(out.contains("p101Examples =\n  []\n"));
    }

    #[test]
    fn exports_every_gallery_grammar() {
        for g in &GRAMMARS {
            let examples: Vec<LinkExample> =
                g.examples().into_iter().map(|text| LinkExample { text, expect: LinkExpect::None }).collect();
            let out = main_hs(g.source, &examples);
            assert!(out.contains("module Main (main) where"), "{}", g.name);
            assert_eq!(out.matches("module ").count(), 1, "{}", g.name);
            // For checking with GHC by hand: P101_EXPORT_DIR=dir cargo test -p ui exports_every
            if let Ok(dir) = std::env::var("P101_EXPORT_DIR") {
                let dir = std::path::Path::new(&dir).join(g.name);
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join("Main.hs"), out).unwrap();
            }
        }
    }
}
