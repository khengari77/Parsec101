//! The example gallery: the spike's grammars and the golden-only ones,
//! built into the app (the same files trunk stages as
//! `fixtures/grammars/<name>/`, see ui/scripts/stage-build.sh), so a click
//! loads one without a fetch.

/// One grammar of the gallery.
pub struct Grammar {
    /// Its folder's name, which is also its fixture's name.
    pub name: &'static str,
    /// What the list shows.
    pub title: &'static str,
    /// One line on what it shows off.
    pub blurb: &'static str,
    /// `UserParser.hs`.
    pub source: &'static str,
    /// `examples.json`, a list of strings.
    examples_json: &'static str,
    /// The event cap its golden trace was made with (`cap`).
    pub cap: Option<u64>,
    /// Whether its golden trace has token events (`tokens`).
    pub tokens: bool,
}

impl Grammar {
    /// The test strings.
    #[must_use]
    pub fn examples(&self) -> Vec<String> {
        serde_json::from_str(self.examples_json).unwrap_or_default()
    }
}

macro_rules! grammar {
    ($dir:literal, $name:literal, $title:literal, $blurb:literal, $cap:expr, $tokens:expr) => {
        Grammar {
            name: $name,
            title: $title,
            blurb: $blurb,
            source: include_str!(concat!("../../../", $dir, "/", $name, "/UserParser.hs")),
            examples_json: include_str!(concat!("../../../", $dir, "/", $name, "/examples.json")),
            cap: $cap,
            tokens: $tokens,
        }
    };
}

/// Every grammar, in the order the gallery lists them.
pub static GRAMMARS: [Grammar; 7] = [
    grammar!(
        "spike/grammars",
        "json",
        "JSON value",
        "Objects, arrays, numbers and escaped strings, with between, sepBy and choice.",
        None,
        false
    ),
    grammar!(
        "spike/grammars",
        "expr",
        "Expression language",
        "Operators by precedence with buildExpressionParser, and a lexer from Text.Parsec.Token.",
        None,
        false
    ),
    grammar!(
        "spike/grammars",
        "date",
        "ISO date",
        "Fixed-width fields with count digit, each labelled for its error.",
        None,
        false
    ),
    grammar!(
        "spike/grammars",
        "ints",
        "Integer list",
        "Comma-separated integers read into Int, overflow included.",
        None,
        false
    ),
    grammar!(
        "parsec-traced/golden/grammars",
        "choice",
        "Choice and try",
        "What <|> commits to, what try rewinds, notFollowedBy and fail, with token events on.",
        None,
        true
    ),
    grammar!(
        "parsec-traced/golden/grammars",
        "unicode",
        "Arabic and emoji",
        "Non-ASCII input and labels; offsets count code points.",
        None,
        false
    ),
    grammar!(
        "parsec-traced/golden/grammars",
        "capped",
        "A capped trace",
        "A small event cap cuts the trace short; the result is still complete.",
        Some(12),
        false
    ),
];

/// The grammar named `name`.
#[cfg(test)]
#[must_use]
pub fn find(name: &str) -> Option<&'static Grammar> {
    GRAMMARS.iter().find(|g| g.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_grammar_loads() {
        for g in &GRAMMARS {
            assert!(g.source.contains("parser"), "{}", g.name);
            assert!(!g.examples().is_empty(), "{}", g.name);
        }
    }

    #[test]
    fn options_match_the_golden_files() {
        let cap: u64 =
            include_str!("../../../parsec-traced/golden/grammars/capped/cap").trim().parse().unwrap();
        assert_eq!(find("capped").unwrap().cap, Some(cap));
        assert!(find("choice").unwrap().tokens);
    }
}
