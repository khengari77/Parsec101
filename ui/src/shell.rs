//! Pure helpers for the shell's panels (`layout.rs`, `panels/source.rs`,
//! `panels/tests.rs`), kept apart so they are tested natively. Owned by
//! agent B.

/// `UserParser.hs:12:5` (or `UserParser.hs:12:`) in a runtime message.
pub fn location_in(message: &str) -> Option<(u32, Option<u32>)> {
    const FILE: &str = "UserParser.hs:";
    let rest = &message[message.find(FILE)? + FILE.len()..];
    let digits = |s: &str| s.chars().take_while(char::is_ascii_digit).collect::<String>();
    let line_digits = digits(rest);
    let line: u32 = line_digits.parse().ok()?;
    let column = rest[line_digits.len()..].strip_prefix(':').and_then(|s| digits(s).parse().ok());
    Some((line, column))
}

/// The `parser :: T` line's type, if the module has one.
pub fn parser_type(source: &str) -> Option<String> {
    source.lines().find_map(|l| {
        let rest = l.strip_prefix("parser")?.trim_start().strip_prefix("::")?;
        Some(rest.trim().to_string()).filter(|t| !t.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_location_in_a_runtime_message() {
        assert_eq!(location_in("UserParser.hs:12:5: Prelude.head: empty list"), Some((12, Some(5))));
        assert_eq!(location_in("error, called at UserParser.hs:7:3 in main"), Some((7, Some(3))));
        assert_eq!(location_in("UserParser.hs:9: oops"), Some((9, None)));
        assert_eq!(location_in("Prelude.head: empty list"), None);
    }

    #[test]
    fn reads_the_parser_type() {
        assert_eq!(parser_type("module M where\nparser :: P JSON\nparser = x"), Some("P JSON".into()));
        assert_eq!(parser_type("parserX :: Int"), None);
        assert_eq!(parser_type("p = 1"), None);
    }
}
