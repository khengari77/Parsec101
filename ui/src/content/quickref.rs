//! The quick reference: Text.Parsec's combinators and primitives, in our
//! own words, grouped by category. `Parser a` stands for
//! `Parsec String () a`, the only parser type the playground runs (String
//! input, no user state), so the user-state functions are left out, and so
//! are `setInput` and `setPosition`, which the trace can't follow.
//!
//! In `doc`, text between backquotes is code.

/// A category of the reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// Text.Parsec.Char.
    Characters,
    /// Repetition and structure, Text.Parsec.Combinator.
    Combinators,
    /// Functor, Applicative and Monad on parsers.
    Sequencing,
    /// `<|>`, `try`, labels and failures.
    Backtracking,
    /// Text.Parsec.Expr.
    Expressions,
    /// Text.Parsec.Token and Text.Parsec.Language.
    Tokens,
    /// Running, positions and the input.
    Running,
}

impl Category {
    /// Every category, in the order the chips show them.
    pub const ALL: [Self; 7] = [
        Self::Characters,
        Self::Combinators,
        Self::Sequencing,
        Self::Backtracking,
        Self::Expressions,
        Self::Tokens,
        Self::Running,
    ];

    /// The chip's text, one word.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Characters => "Characters",
            Self::Combinators => "Combinators",
            Self::Sequencing => "Sequencing",
            Self::Backtracking => "Backtracking",
            Self::Expressions => "Expressions",
            Self::Tokens => "Tokens",
            Self::Running => "Running",
        }
    }
}

/// One entry.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    /// The name, as written in code (operators in parentheses).
    pub name: &'static str,
    /// The type, after `::`.
    pub sig: &'static str,
    /// Its category.
    pub cat: Category,
    /// What it does, in a line or two.
    pub doc: &'static str,
    /// A tiny example; what the entry copies.
    pub example: &'static str,
}

impl Entry {
    /// Whether the entry matches a search: every word of it appears in the
    /// name, the type, the text or the category.
    #[must_use]
    pub fn matches(&self, query: &str) -> bool {
        let hay = format!("{} {} {} {}", self.name, self.sig, self.doc, self.cat.label()).to_lowercase();
        query.split_whitespace().all(|w| hay.contains(&w.to_lowercase()))
    }
}

/// Splits `doc` into text and code parts (`true` for code).
#[must_use]
pub fn doc_parts(doc: &str) -> Vec<(bool, &str)> {
    doc.split('`').enumerate().filter(|(_, s)| !s.is_empty()).map(|(i, s)| (i % 2 == 1, s)).collect()
}

/// The entries in `cat`, or in all of them, that match `query`, best
/// first: names equal to the query, then names starting with it, then
/// names containing it, then the rest, each group in reference order.
#[must_use]
pub fn search(cat: Option<Category>, query: &str) -> Vec<&'static Entry> {
    let q = query.trim().to_lowercase();
    let mut found: Vec<&Entry> =
        ENTRIES.iter().filter(|e| cat.is_none_or(|c| e.cat == c) && e.matches(&q)).collect();
    if !q.is_empty() {
        found.sort_by_key(|e| {
            let name = e.name.trim_start_matches('(').trim_end_matches(')').to_lowercase();
            if name == q {
                0
            } else if name.starts_with(&q) {
                1
            } else if name.contains(&q) {
                2
            } else {
                3
            }
        });
    }
    found
}

use Category::{Backtracking, Characters, Combinators, Expressions, Running, Sequencing, Tokens};

macro_rules! entries {
    ($($cat:ident $name:literal :: $sig:literal; $doc:literal; $ex:literal;)*) => {
        &[$(Entry { name: $name, sig: $sig, cat: $cat, doc: $doc, example: $ex }),*]
    };
}

/// Every entry, by category.
pub static ENTRIES: &[Entry] = entries![
    // ------------------------------------------------------------ characters
    Characters "char" :: "Char -> Parser Char";
        "Exactly this character.";
        "char ','";
    Characters "anyChar" :: "Parser Char";
        "Any one character; fails only at the end of the input.";
        "anyChar";
    Characters "oneOf" :: "[Char] -> Parser Char";
        "One character from the list.";
        "oneOf \"+-*/\"";
    Characters "noneOf" :: "[Char] -> Parser Char";
        "One character that is not in the list.";
        "many (noneOf \"\\\"\\\\\")";
    Characters "satisfy" :: "(Char -> Bool) -> Parser Char";
        "One character the predicate accepts. Every other character parser is built on it.";
        "satisfy (\\c -> c /= '\\n')";
    Characters "string" :: "String -> Parser String";
        "Exactly this text. On a partial match it fails after consuming the shared prefix, so `<|>` won't try the next branch: use `try` or `string'`.";
        "try (string \"let\") <|> string \"lambda\"";
    Characters "string'" :: "String -> Parser String";
        "Like `string`, but consumes nothing when it fails, so alternatives that share a prefix just work.";
        "string' \"car\" <|> string' \"cdr\"";
    Characters "letter" :: "Parser Char";
        "A Unicode letter (labelled \"letter\").";
        "many1 letter";
    Characters "digit" :: "Parser Char";
        "An ASCII digit, 0 to 9.";
        "read <$> many1 digit :: Parser Int";
    Characters "alphaNum" :: "Parser Char";
        "A letter or a digit.";
        "(:) <$> letter <*> many alphaNum";
    Characters "upper" :: "Parser Char";
        "An upper-case letter; `lower` is a lower-case one.";
        "(:) <$> upper <*> many lower";
    Characters "hexDigit" :: "Parser Char";
        "A hexadecimal digit: 0-9, a-f or A-F.";
        "count 4 hexDigit";
    Characters "space" :: "Parser Char";
        "One white-space character, newlines and tabs included.";
        "space";
    Characters "spaces" :: "Parser ()";
        "Skips any amount of white space, none included (labelled \"white space\").";
        "lexeme p = p <* spaces";
    Characters "newline" :: "Parser Char";
        "A line feed, `'\\n'`.";
        "line `sepBy` newline";
    Characters "endOfLine" :: "Parser Char";
        "A line ending, `\"\\n\"` or `\"\\r\\n\"`; returns `'\\n'`.";
        "many (noneOf \"\\r\\n\") `endBy` endOfLine";
    Characters "tab" :: "Parser Char";
        "A tab character.";
        "field `sepBy` tab";
    // ----------------------------------------------------------- combinators
    Combinators "many" :: "Parser a -> Parser [a]";
        "Zero or more times, as many as possible. If the parser can succeed without consuming, parsec stops with an error instead of looping.";
        "many digit";
    Combinators "many1" :: "Parser a -> Parser [a]";
        "One or more times.";
        "many1 (oneOf \"01\")";
    Combinators "skipMany" :: "Parser a -> Parser ()";
        "Zero or more times, throwing the results away. `skipMany1` needs at least one.";
        "skipMany (char ' ')";
    Combinators "sepBy" :: "Parser a -> Parser sep -> Parser [a]";
        "Zero or more items with a separator between them; none after the last. `sepBy1` needs at least one item.";
        "number `sepBy` char ','";
    Combinators "sepEndBy" :: "Parser a -> Parser sep -> Parser [a]";
        "Like `sepBy`, but a separator may also follow the last item.";
        "stmt `sepEndBy` char ';'";
    Combinators "endBy" :: "Parser a -> Parser sep -> Parser [a]";
        "Zero or more items, each followed by the separator.";
        "line `endBy` newline";
    Combinators "between" :: "Parser open -> Parser close -> Parser a -> Parser a";
        "The parser between an opening and a closing parser; keeps only its result.";
        "between (char '[') (char ']') items";
    Combinators "count" :: "Int -> Parser a -> Parser [a]";
        "Exactly n times.";
        "count 4 digit";
    Combinators "manyTill" :: "Parser a -> Parser end -> Parser [a]";
        "Repeats the first parser until the second succeeds; the end's result is dropped.";
        "string \"--\" *> manyTill anyChar newline";
    Combinators "chainl1" :: "Parser a -> Parser (a -> a -> a) -> Parser a";
        "One or more items joined by operators, grouped to the left: `1-2-3` is `(1-2)-3`. The usual cure for left recursion.";
        "term `chainl1` ((-) <$ char '-')";
    Combinators "chainr1" :: "Parser a -> Parser (a -> a -> a) -> Parser a";
        "Like `chainl1`, grouped to the right: `2^3^2` is `2^(3^2)`.";
        "factor `chainr1` ((^) <$ char '^')";
    Combinators "eof" :: "Parser ()";
        "Succeeds only at the end of the input. Without it, a parser may stop early and leave input unread.";
        "parser = spaces *> value <* eof";
    Combinators "lookAhead" :: "Parser a -> Parser a";
        "Runs the parser but gives back the input it consumed.";
        "lookAhead (char '{')";
    Combinators "notFollowedBy" :: "Show a => Parser a -> Parser ()";
        "Succeeds, consuming nothing, when the parser fails here. Keeps a keyword from matching the start of a longer name.";
        "try (string \"let\" <* notFollowedBy alphaNum)";
    // ------------------------------------------------------------ sequencing
    Sequencing "(<$>)" :: "(a -> b) -> Parser a -> Parser b";
        "Applies a function to the parser's result.";
        "JNumber <$> number";
    Sequencing "(<$)" :: "a -> Parser b -> Parser a";
        "Runs the parser and returns the given value instead of its result.";
        "JNull <$ string \"null\"";
    Sequencing "(<*>)" :: "Parser (a -> b) -> Parser a -> Parser b";
        "Runs both in order and applies the first result to the second.";
        "(,) <$> key <*> value";
    Sequencing "(*>)" :: "Parser a -> Parser b -> Parser b";
        "Runs both in order and keeps the right result.";
        "char '-' *> number";
    Sequencing "(<*)" :: "Parser a -> Parser b -> Parser a";
        "Runs both in order and keeps the left result.";
        "number <* spaces";
    Sequencing "do" :: "Parser a";
        "Runs the steps in order; each `x <- p` names a result for the later steps.";
        "do { y <- year; _ <- char '-'; m <- month; return (y, m) }";
    Sequencing "pure" :: "a -> Parser a";
        "Succeeds with the value and consumes nothing; `return` is the same.";
        "sign = (negate <$ char '-') <|> pure id";
    // ---------------------------------------------------------- backtracking
    Backtracking "(<|>)" :: "Parser a -> Parser a -> Parser a";
        "Tries the left parser; only if it fails without consuming input does it try the right one. A left side that consumed and then failed wins, and the Debugger shows a commit. Wrap it in `try` to backtrack.";
        "keyword \"in\" <|> identifier";
    Backtracking "try" :: "Parser a -> Parser a";
        "On failure, acts as if nothing was consumed, so the next alternative of `<|>` gets its turn. The Debugger shows a rewind.";
        "try (string \"let\") <|> string \"lambda\"";
    Backtracking "choice" :: "[Parser a] -> Parser a";
        "The first parser of the list that succeeds, by the rules of `<|>`.";
        "choice [array, object, number]";
    Backtracking "option" :: "a -> Parser a -> Parser a";
        "The parser's result, or the default when it fails without consuming.";
        "option \"\" (string \"-\")";
    Backtracking "optionMaybe" :: "Parser a -> Parser (Maybe a)";
        "`Just` the result, or `Nothing` when it fails without consuming.";
        "optionMaybe (char '+')";
    Backtracking "optional" :: "Parser a -> Parser ()";
        "Runs the parser if it can and drops the result.";
        "optional (char ',')";
    Backtracking "(<?>)" :: "Parser a -> String -> Parser a";
        "Names the parser. The name replaces its expected list in errors, and each named parser on the way to the result is a coloured span here.";
        "many1 digit <?> \"number\"";
    Backtracking "label" :: "Parser a -> String -> Parser a";
        "The same as `<?>`, as a function.";
        "label (many1 digit) \"number\"";
    Backtracking "unexpected" :: "String -> Parser a";
        "Fails with an \"unexpected …\" message, consuming nothing.";
        "unexpected \"tab\"";
    Backtracking "fail" :: "String -> Parser a";
        "Fails with this message, consuming nothing.";
        "if n > 12 then fail \"no such month\" else pure n";
    Backtracking "parserZero" :: "Parser a";
        "Always fails, with no message; `empty` and `mzero` are the same.";
        "parserZero";
    // ----------------------------------------------------------- expressions
    Expressions "buildExpressionParser" :: "OperatorTable String () Identity a -> Parser a -> Parser a";
        "An expression parser from a table of operators and a parser for the terms between them. Needs `import Text.Parsec.Expr` and `Identity` from `Data.Functor.Identity`.";
        "expr = buildExpressionParser table term";
    Expressions "OperatorTable" :: "[[Operator String () Identity a]]";
        "Rows of operators, the tightest-binding row first; operators in a row share a precedence.";
        "table = [ [Prefix (negate <$ char '-')]\n        , [Infix ((*) <$ char '*') AssocLeft]\n        , [Infix ((+) <$ char '+') AssocLeft] ]";
    Expressions "Infix" :: "Parser (a -> a -> a) -> Assoc -> Operator String () Identity a";
        "A binary operator: the parser reads the operator and returns the function that combines both sides.";
        "Infix ((-) <$ symbol \"-\") AssocLeft";
    Expressions "Prefix" :: "Parser (a -> a) -> Operator String () Identity a";
        "An operator before its operand.";
        "Prefix (negate <$ symbol \"-\")";
    Expressions "Postfix" :: "Parser (a -> a) -> Operator String () Identity a";
        "An operator after its operand.";
        "Postfix (factorial <$ symbol \"!\")";
    Expressions "Assoc" :: "AssocLeft | AssocRight | AssocNone";
        "How operators of one row group: from the left, from the right, or not at all (`a == b == c` is then an error).";
        "Infix ((^) <$ symbol \"^\") AssocRight";
    // ---------------------------------------------------------------- tokens
    Tokens "makeTokenParser" :: "LanguageDef () -> TokenParser ()";
        "A lexer from a language definition: identifiers, operators, literals and comments, each skipping the white space after it. Import `Text.Parsec.Token` qualified, say as `Tok`.";
        "lexer = Tok.makeTokenParser emptyDef";
    Tokens "emptyDef" :: "LanguageDef st";
        "A language with no comments, keywords or operators, from `Text.Parsec.Language`; set the fields you need. `haskellDef` and `javaStyle` are ready-made.";
        "emptyDef { Tok.commentLine = \"--\", Tok.reservedNames = [\"let\", \"in\"] }";
    Tokens "Tok.identifier" :: "TokenParser () -> Parser String";
        "A name that is not a reserved word.";
        "identifier = Tok.identifier lexer";
    Tokens "Tok.reserved" :: "TokenParser () -> String -> Parser ()";
        "A reserved word, not followed by a letter of an identifier.";
        "Tok.reserved lexer \"let\"";
    Tokens "Tok.reservedOp" :: "TokenParser () -> String -> Parser ()";
        "A reserved operator, not followed by more operator characters.";
        "Tok.reservedOp lexer \"->\"";
    Tokens "Tok.symbol" :: "TokenParser () -> String -> Parser String";
        "This exact text, then white space.";
        "Tok.symbol lexer \"=\"";
    Tokens "Tok.lexeme" :: "TokenParser () -> Parser a -> Parser a";
        "The parser, then the white space and comments after it.";
        "Tok.lexeme lexer (many1 digit)";
    Tokens "Tok.whiteSpace" :: "TokenParser () -> Parser ()";
        "White space and comments. Use it once at the start; every token skips what follows it.";
        "parser = Tok.whiteSpace lexer *> program <* eof";
    Tokens "Tok.parens" :: "TokenParser () -> Parser a -> Parser a";
        "The parser between `(` and `)`; `brackets`, `braces` and `angles` do the same for the other pairs.";
        "Tok.parens lexer expr";
    Tokens "Tok.commaSep" :: "TokenParser () -> Parser a -> Parser [a]";
        "Items separated by commas; `semiSep` uses semicolons, and the `1` forms need one item.";
        "Tok.brackets lexer (Tok.commaSep lexer expr)";
    Tokens "Tok.integer" :: "TokenParser () -> Parser Integer";
        "A signed decimal, hexadecimal or octal integer; `natural` has no sign.";
        "Tok.integer lexer";
    Tokens "Tok.naturalOrFloat" :: "TokenParser () -> Parser (Either Integer Double)";
        "A natural number or a floating-point one, whichever the text is; `float` takes only the latter.";
        "either Num Dbl <$> Tok.naturalOrFloat lexer";
    Tokens "Tok.stringLiteral" :: "TokenParser () -> Parser String";
        "A string in double quotes, with Haskell's escapes.";
        "Str <$> Tok.stringLiteral lexer";
    Tokens "Tok.charLiteral" :: "TokenParser () -> Parser Char";
        "A character in single quotes, with Haskell's escapes.";
        "Tok.charLiteral lexer";
    // --------------------------------------------------------------- running
    Running "parser" :: "Parsec String () a";
        "What the playground runs: export it from `module UserParser`. Its result needs a `Show` instance; each test string runs it from the start.";
        "module UserParser (parser) where\n\nimport Text.Parsec\n\nparser :: Parsec String () [String]\nparser = many1 letter `sepBy` char ',' <* eof";
    Running "parse" :: "Parser a -> SourceName -> String -> Either ParseError a";
        "Runs a parser in your own program; the source name only appears in error messages. The exported Main.hs uses it.";
        "parse parser \"input\" \"1,2,3\"";
    Running "getPosition" :: "Parser SourcePos";
        "Where the parser is: source name, line and column, both counted from 1.";
        "do { pos <- getPosition; x <- item; pure (sourceLine pos, x) }";
    Running "sourceLine" :: "SourcePos -> Line";
        "The line of a position; `sourceColumn` gives the column. A tab moves the column on to the next of 1, 9, 17 and so on.";
        "sourceColumn <$> getPosition";
    Running "getInput" :: "Parser String";
        "The input that is still unread.";
        "do { rest <- getInput; pure (length rest) }";
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_category_has_entries() {
        for c in Category::ALL {
            assert!(ENTRIES.iter().any(|e| e.cat == c), "{c:?}");
        }
    }

    #[test]
    fn names_are_unique_and_entries_complete() {
        let mut names: Vec<&str> = ENTRIES.iter().map(|e| e.name).collect();
        names.sort_unstable();
        let n = names.len();
        names.dedup();
        assert_eq!(names.len(), n);
        for e in ENTRIES {
            assert!(!e.sig.is_empty() && !e.doc.is_empty() && !e.example.is_empty(), "{}", e.name);
            assert_eq!(e.doc.matches('`').count() % 2, 0, "unbalanced backquotes in {}", e.name);
        }
    }

    #[test]
    fn searches() {
        assert_eq!(search(None, "sepby")[0].name, "sepBy");
        assert_eq!(search(None, "try")[0].name, "try");
        assert_eq!(search(None, "  ").len(), ENTRIES.len());
        assert!(search(Some(Category::Tokens), "").iter().all(|e| e.cat == Category::Tokens));
        assert!(search(None, "backtrack rewind").iter().any(|e| e.name == "try"));
        assert!(search(None, "zzzz").is_empty());
        assert_eq!(search(None, "<|>")[0].name, "(<|>)");
    }

    #[test]
    fn splits_code_in_docs() {
        assert_eq!(doc_parts("use `try` here"), vec![(false, "use "), (true, "try"), (false, " here")]);
        assert_eq!(doc_parts("`a`"), vec![(true, "a")]);
    }
}
