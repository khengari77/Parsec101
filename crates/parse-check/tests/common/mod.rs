//! Modules shared by the fixed tests and the property tests.

/// Haskell modules in the repo, among them every grammar the app's gallery
/// ships (the UI waits 1.5 s instead of 300 ms after an edit to one that
/// doesn't parse), plus small modules in the style users will paste. Shared
/// with the property tests.
pub const CORPUS: &[(&str, &str)] = &[
    ("date", include_str!("../../../../spike/grammars/date/UserParser.hs")),
    ("json", include_str!("../../../../spike/grammars/json/UserParser.hs")),
    ("expr", include_str!("../../../../spike/grammars/expr/UserParser.hs")),
    ("ints", include_str!("../../../../spike/grammars/ints/UserParser.hs")),
    ("capped", include_str!("../../../../parsec-traced/golden/grammars/capped/UserParser.hs")),
    ("choice", include_str!("../../../../parsec-traced/golden/grammars/choice/UserParser.hs")),
    ("throws", include_str!("../../../../parsec-traced/golden/grammars/throws/UserParser.hs")),
    ("unicode", include_str!("../../../../parsec-traced/golden/grammars/unicode/UserParser.hs")),
    ("harness", include_str!("../../../../spike/hs/Harness.hs")),
    ("driver", include_str!("../../../../spike/hs/P101Driver.hs")),
    ("differential", include_str!("../../../../spike/test/Differential.hs")),
    ("left-recursion", include_str!("../../../../spike/bench/runaway/LeftRecursion.hs")),
    ("styles", include_str!("../corpus/Styles.hs")),
];
