-- Parsec101: the parsers of the differential and trace tests, written once
-- and compiled twice: by Up.hs against upstream parsec, and by Fork.hs
-- against parsec-traced. The including module imports Text.Parsec,
-- Text.Parsec.String (Parser), Text.Parsec.Expr, Text.Parsec.Language
-- (haskellDef) and Text.Parsec.Token as Tok, from its package, and
-- RandomParser.

toParser :: P -> Parser String
toParser p = case p of
  Chr c -> (: []) <$> char c
  Str s -> string s
  AnyC -> (: []) <$> anyChar
  Lbl l q -> toParser q <?> l
  Seq a b -> (++) <$> toParser a <*> toParser b
  Alt a b -> toParser a <|> toParser b
  Try q -> try (toParser q)
  Many q -> concat <$> many (toParser q)
  Opt q -> option "" (toParser q)
  Look q -> lookAhead (toParser q)
  NotF q -> "" <$ notFollowedBy (toParser q)
  Fail -> fail "boom"
  Pure -> pure ""

-- | The parser, then the input it left.
withRest :: P -> Parser (String, String)
withRest p = (,) <$> toParser p <*> getInput

-- | Expressions over a Haskell-style lexer: numbers (natural and float),
-- identifiers, strings, characters, comments, nesting, prefix and infix
-- operators of three precedences. Most of Text.Parsec.Token and
-- Text.Parsec.Expr is in play.
expr :: Parser String
expr = Tok.whiteSpace lexer *> e <* eof
  where
    lexer = Tok.makeTokenParser haskellDef
    e = buildExpressionParser table term <?> "expression"
    term = Tok.parens lexer e
       <|> either show show <$> Tok.naturalOrFloat lexer
       <|> Tok.identifier lexer
       <|> show <$> Tok.stringLiteral lexer
       <|> show <$> Tok.charLiteral lexer
       <|> (concat <$> Tok.brackets lexer (Tok.commaSep lexer e))
       <?> "term"
    table =
      [ [Prefix (("neg " ++) <$ Tok.reservedOp lexer "-")]
      , [bin "*" AssocLeft, bin "/" AssocLeft]
      , [bin "+" AssocLeft, bin "-" AssocLeft]
      , [bin "==" AssocNone]
      ]
    bin o = Infix ((\x y -> "(" ++ x ++ o ++ y ++ ")") <$ Tok.reservedOp lexer o)

-- | The fragments that 'expr' inputs are made of.
exprFragments :: [String]
exprFragments =
  [ "1", "23", "4.5", "6e2", "0x1F", "x", "y1", "let", "+", "-", "*", "/", "=="
  , "(", ")", "[", "]", ",", " ", "\n", "\t", "\"s\"", "\"\\n\"", "'c'"
  , "-- c\n", "{-", "-}", "😀", "ب" ]

-- | 'withRest' run on an input, shown: the result and the input left, or
-- the error, with its position and messages.
runShown :: P -> String -> String
runShown p = show . runParser (withRest p) () ""

-- | 'expr' run on an input, shown.
exprShown :: String -> String
exprShown = show . runParser expr () ""
