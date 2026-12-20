-- Parsec101: the parsers of the differential and trace tests, written once
-- and compiled twice: by Up.hs against upstream parsec, and by Fork.hs
-- against parsec-traced. The including module imports, from its package,
-- Text.Parsec, Text.Parsec.Error
-- (errorMessages, messageString), Text.Parsec.Pos (updatePosChar),
-- Text.Parsec.String (Parser), Text.Parsec.Expr, Text.Parsec.Language
-- (haskellDef) and Text.Parsec.Token as Tok; from mtl, ReaderT, runReaderT,
-- ask, local, throwError and catchError; and RandomParser.

-- | The user state counts the tokens 'TokU' took.
toParser :: Monad m => P -> ParsecT String Int m String
toParser p = case p of
  Chr c -> (: []) <$> char c
  Str s -> string s
  Str' s -> string' s
  TokU c -> tokenPrimEx show (\pos x _ -> updatePosChar pos x) (Just (\_ _ _ u -> u + 1))
                        (\x -> if x == c then Just [x] else Nothing)
  AnyC -> (: []) <$> anyChar
  Lbl l q -> toParser q <?> l
  Lbls ls q -> labels (toParser q) ls
  Seq a b -> (++) <$> toParser a <*> toParser b
  Alt a b -> toParser a <|> toParser b
  Try q -> try (toParser q)
  Many q -> concat <$> many (toParser q)
  Many1 q -> concat <$> many1 (toParser q)
  SepBy a b -> concat <$> sepBy (toParser a) (toParser b)
  Opt q -> option "" (toParser q)
  Look q -> lookAhead (toParser q)
  NotF q -> "" <$ notFollowedBy (toParser q)
  Eof -> "" <$ eof
  Unexp m -> unexpected m
  GetPos -> show <$> getPosition
  Fail -> fail "boom"
  Pure -> pure ""

-- | The parser, then the input it left.
withRest :: Monad m => P -> ParsecT String Int m (String, String)
withRest p = (,) <$> toParser p <*> getInput

-- | 'withRest', then the position it ended at and the user state.
withAll :: P -> Parsec String Int (String, String, SourcePos, Int)
withAll p = (\(r, i) pos u -> (r, i, pos, u)) <$> withRest p <*> getPosition <*> getState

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

-- | A result shown, or an error shown both ways: its position and each
-- message, constructor and text, then as parsec renders it.
shownResult :: Show a => Either ParseError a -> String
shownResult = either (("Left " ++) . shownError) (("Right " ++) . show)
  where
    shownError e =
      show (errorPos e, [ (fromEnum m, messageString m) | m <- errorMessages e ])
      ++ "\n" ++ show e

-- | 'withAll' run on an input from user state 0, shown.
runShown :: P -> String -> String
runShown p = shownResult . runParser (withAll p) 0 ""

-- | The parser over Reader and Either: once under 'local', then again with
-- a 'throwError' after it, caught; the handler runs from the state the
-- parser started in.
monadShown :: P -> String -> String
monadShown p s = show (fmap shownResult (runReaderT (runParserT m 0 "" s) (0 :: Int)))
  where
    m :: ParsecT String Int (ReaderT Int (Either String)) ((String, Int), String, String)
    m = do
      x <- local (+ 1) ((,) <$> toParser p <*> ask)
      y <- (toParser p *> throwError "thrown") `catchError` (\e -> (e ++) <$> getInput)
      (,,) x y <$> getInput

-- | 'expr' run on an input, shown.
exprShown :: String -> String
exprShown = shownResult . runParser expr () ""
