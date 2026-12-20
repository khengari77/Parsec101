//! Data derived from the trace for the panels (ui/CONTRACT.md, "Derived
//! data"). Owned by agent D; the bootstrap leaves only the offset
//! conversion, which the editors need from the start.
//!
//! Pure: no Leptos and no browser, so it builds and tests natively
//! (`cargo test -p ui`).

/// The UTF-16 offset of code point `cp` in `text`, clamped to the end. The
/// trace counts code points; CodeMirror counts UTF-16 units. This and the
/// JS bridge are the only places that convert.
#[must_use]
pub fn cp_to_utf16(text: &str, cp: u64) -> usize {
    text.chars().take(usize::try_from(cp).unwrap_or(usize::MAX)).map(char::len_utf16).sum()
}

#[cfg(test)]
mod tests {
    use super::cp_to_utf16;

    #[test]
    fn counts_utf16_units() {
        assert_eq!(cp_to_utf16("abc", 2), 2);
        // An emoji is one code point and two UTF-16 units.
        assert_eq!(cp_to_utf16("a😀b", 2), 3);
        // Arabic letters are one unit each.
        assert_eq!(cp_to_utf16("بسم", 2), 2);
        assert_eq!(cp_to_utf16("ab", 10), 2);
    }
}
