-- Parsec101: tests of the trace (Text.Parsec.Trace).
--
-- Unit cases, one or more per event kind, and QuickCheck properties over
-- random parsers built from parsec's combinators:
--
--   * tracing changes no result: the traced run returns what 'runParser'
--     returns, whatever the options;
--   * the trace is exactly what a small reference model of the parse
--     predicts: every label event in order, every span, and the result;
--   * the offset is the number of code points consumed;
--   * spans nest, siblings are in input order, and each span lies inside
--     the consumed input and has its 'Ok' event;
--   * label events bracket properly, with depth the nesting level;
--   * the cap keeps the first events and spans, and marks the result
--     truncated.
--
-- The random parsers are in RandomParser.hs and Parsers.inc, with the
-- QuickCheck settings (P101_QC_SCALE, P101_QC_SEED).
module Main (main) where

import Control.Exception (bracket, finally)
import Data.List (intercalate, isInfixOf, isPrefixOf, isSuffixOf)
import GHC.IO.Handle (hDuplicate, hDuplicateTo)
import System.Directory
  (createDirectory, getTemporaryDirectory, removeDirectoryRecursive, removeFile, withCurrentDirectory)
import System.IO (IOMode (WriteMode), hClose, hFlush, openTempFile, readFile', stdout, withFile)
import System.IO.Unsafe (unsafePerformIO)
import Test.QuickCheck
import Test.Tasty (TestTree, defaultMain, testGroup)
import Test.Tasty.HUnit (Assertion, assertBool, assertFailure, testCase, (@?=))
import Text.Parsec
import Text.Parsec.Pos (newPos)
import Text.Parsec.String (Parser)
import Text.Parsec.Trace
import Text.Parsec.Trace.Run (runExamples)

import Fork (withRest)
import RandomParser

main :: IO ()
main = do
  qc <- qcSettings 500
  -- Before tasty starts: this case captures stdout, which tasty's reporter
  -- writes to while tests run.
  nonceRun <- inExDir [("n", "1"), ("0", ""), ("nonce", "0123abcd")] $
    runExamples readsNonce >> readFile' "ex/nonce"
  defaultMain $ testGroup "parsec-traced trace"
    [ testGroup "unit" (harnessNonce nonceRun : units)
    , testGroup "properties" (properties qc)
    ]

------------------------------------------------------------------------------
-- Unit cases

tr :: Parser a -> String -> (Either ParseError a, TraceResult)
tr p = runParserTraced defaultTraceOptions p () ""

trTokens :: Parser a -> String -> (Either ParseError a, TraceResult)
trTokens p = runParserTraced defaultTraceOptions { traceTokens = True } p () ""

-- | A random parser, then the input it left, from user state 0.
trP :: P -> String -> (Either ParseError (String, String), TraceResult)
trP p = runParserTraced defaultTraceOptions (withRest p) 0 ""

-- (kind, label, at, end, depth) of the non-token events
evs :: TraceResult -> [(EventKind, String, Int, Int, Int)]
evs r = [ (evKind e, evLabel e, evAt e, evEnd e, evDepth e)
        | e <- traceEvents r, not (evToken e) ]

-- | 'char' without its label, so that only the test's labels show.
sym :: Char -> Parser Char
sym c = satisfy (== c)

failed :: Either ParseError a -> Assertion
failed = assertBool "the parse should fail" . either (const True) (const False)

spans :: TraceResult -> [(String, Int, Int, Int)]
spans r = [ (spanName s, spanStart s, spanEnd s, spanDepth s) | s <- traceSpans r ]

units :: [TestTree]
units =
  [ testCase "labels: enter, ok, fail-empty, and spans with depth" $ do
      let (res, r) = tr (many1 digit <?> "num") "12x"
      res @?= Right "12"
      evs r @?=
        [ (EvEnter, "num", 0, 0, 0)
        , (EvEnter, "digit", 0, 0, 1), (EvOk, "digit", 0, 1, 1)
        , (EvEnter, "digit", 1, 1, 1), (EvOk, "digit", 1, 2, 1)
        , (EvEnter, "digit", 2, 2, 1), (EvFailEmpty, "digit", 2, 2, 1)
        , (EvOk, "num", 0, 2, 0) ]
      spans r @?= [("digit", 0, 1, 1), ("digit", 1, 2, 1), ("num", 0, 2, 0)]
      traceConsumed r @?= 2
      traceTruncated r @?= False

  , testCase "fail-consumed carries the error's offset" $ do
      let (res, r) = tr ((sym 'a' >> sym 'b') <?> "ab") "ac"
      failed res
      evs r @?= [(EvEnter, "ab", 0, 0, 0), (EvFailConsumed, "ab", 0, 1, 0)]
      spans r @?= []
      traceConsumed r @?= 1

  , testCase "commit: <|> skips its right side" $ do
      let (res, r) = tr (string "ab" <|> string "ac") "ac"
      failed res
      evs r @?= [(EvCommit, "", 0, 0, 0)]

  , testCase "rewind: try lets <|> backtrack" $ do
      let (res, r) = tr (try (string "ab") <|> string "ac") "ac"
      res @?= Right "ac"
      evs r @?= [(EvRewind, "", 0, 0, 0)]
      traceConsumed r @?= 2

  , testCase "rewind and commit name the innermost label" $ do
      let (_, r) = tr ((try (string "ab") <|> string "ac") <?> "pair") "ac"
      evs r @?= [(EvEnter, "pair", 0, 0, 0), (EvRewind, "pair", 0, 0, 1), (EvOk, "pair", 0, 2, 0)]

  , testCase "spans of an abandoned branch disappear, its events stay" $ do
      let p = try ((sym 'a' <?> "A") >> sym 'x') <|> (sym 'a' <?> "B")
          (res, r) = tr p "a"
      res @?= Right 'a'
      spans r @?= [("B", 0, 1, 0)]
      evs r @?=
        [ (EvEnter, "A", 0, 0, 0), (EvOk, "A", 0, 1, 0), (EvRewind, "", 0, 1, 0)
        , (EvEnter, "B", 0, 0, 0), (EvOk, "B", 0, 1, 0) ]

  , testCase "offsets count code points (emoji, Arabic)" $ do
      let (res, r) = tr ((string "😀" <?> "e") >> (many1 (oneOf "بت") <?> "ar") >> getInput) "😀بتx"
      res @?= Right "x"
      spans r @?= [("e", 0, 1, 0), ("ar", 1, 3, 0)]
      traceConsumed r @?= 3

  , testCase "the error offset is in code points" $ do
      let (res, r) = tr (string "😀😀" >> sym 'b') "😀😀c"
      either (\e -> errorOffset e @?= 2) (const (assertFailure "parsed")) res
      traceConsumed r @?= 2

  , testCase "token events, only with traceTokens" $ do
      let (_, r0) = tr (string "ab" >> char 'c') "abd"
      filter evToken (traceEvents r0) @?= []
      let (_, r) = trTokens (string "ab" >> char 'c') "abd"
          toks = [ (evKind e, evLabel e, evAt e, evEnd e, evDepth e)
                 | e <- traceEvents r, evToken e ]
      -- satisfy shows a token as a string, and char 'c' is labelled "\"c\""
      toks @?= [(EvOk, "\"ab\"", 0, 2, 0), (EvFailEmpty, "\"d\"", 2, 2, 1)]

  , testCase "the cap keeps the first events and marks truncation" $ do
      let o = defaultTraceOptions { traceCap = 3 }
          (res, r) = runParserTraced o (many digit) () "" "1234"
          (_, full) = tr (many digit) "1234"
      res @?= Right "1234"
      traceEvents r @?= take 3 (traceEvents full)
      length (traceSpans r) @?= 3
      traceTruncated r @?= True

  , testCase "past the cap, a label is not even looked at" $ do
      -- The name that throws stands for a label's tracing work: once no
      -- event can be stored and the spans are full, none is done.
      let o = defaultTraceOptions { traceCap = 1 }
          p = (anyChar <?> "a") >> (anyChar <?> error "traced past the cap")
          (res, r) = runParserTraced o p () "" "ab"
      res @?= Right 'b'
      spans r @?= [("a", 0, 1, 0)]
      evs r @?= [(EvEnter, "a", 0, 0, 0)]
      traceTruncated r @?= True

  , testCase "lookAhead keeps no spans and does not move the offset" $ do
      let (res, r) = tr (lookAhead (anyChar <?> "L") >> getInput) "ab"
      res @?= Right "ab"
      spans r @?= []
      traceConsumed r @?= 0
      map (\(k, l, _, _, _) -> (k, l)) (evs r) @?= [(EvEnter, "L"), (EvOk, "L")]

  , testCase "setPosition keeps the offset" $ do
      let (_, r) = tr (anyChar >> setPosition (newPos "x" 9 9) >> (anyChar <?> "y")) "ab"
      spans r @?= [("y", 1, 2, 0)]

  , testCase "a user's own next-position function does not break the offset" $ do
      let tok = tokenPrim show (\_ _ _ -> newPos "" 1 1) Just :: Parser Char
          (res, r) = tr (tok >> (tok <?> "t")) "ab"
      res @?= Right 'b'
      spans r @?= [("t", 1, 2, 0)]

  , testCase "mkPT and runParsecT: nothing recorded inside, offset kept" $ do
      let inner = mkPT (runParsecT (anyChar <?> "hidden")) :: Parser Char
          (res, r) = tr (inner >> (anyChar <?> "seen")) "ab"
      res @?= Right 'b'
      spans r @?= [("seen", 1, 2, 0)]

  , testCase "an empty label records nothing" $ do
      let (_, r) = tr (anyChar <?> "") "a"
      evs r @?= []
      spans r @?= []

  , testCase "tracing off: no events and no spans" $ do
      let (res, r) = runParserTraced defaultTraceOptions { traceCap = 0 } (digit <?> "d") () "" "1"
      res @?= Right '1'
      traceEvents r @?= []
      traceSpans r @?= []

  , testCase "positions compare and show as upstream" $ do
      case fst (tr (anyChar >> getPosition) "ab") of
        Left e -> assertFailure (show e)
        Right p1 -> do
          p1 @?= newPos "" 1 2
          show p1 @?= "(line 1, column 2)"
          compare p1 (newPos "" 1 3) @?= LT
  ]

-- | Issue #32: user code that gets IO past the worker's guard must not read
-- the nonce and print a result of its own. 'readsNonce' does IO the way
-- such code would. The arguments are what 'runExamples' printed with it,
-- and what @ex/nonce@ held afterwards.
harnessNonce :: (String, String) -> TestTree
harnessNonce (out, left) = testCase "runExamples: the parser can't read ex/nonce" $ do
  assertBool ("the markers carry the nonce: " ++ out) $
    "@@BEGIN0123abcd@@{" `isPrefixOf` out && "}@@END0123abcd@@\n" `isSuffixOf` out
  assertBool ("the parser read the file as empty: " ++ out) $
    "\"value\":\"\\\"\\\"\"" `isInfixOf` out
  left @?= ""

-- | Reads @ex/nonce@ when its value is shown, after the parse.
readsNonce :: Parser String
readsNonce = return (unsafePerformIO (readFile' "ex/nonce"))
{-# NOINLINE readsNonce #-}

-- | Runs the action in a new directory under the temporary directory, with
-- the files @ex/\<name>@ given, and returns what it printed on stdout.
inExDir :: [(String, String)] -> IO a -> IO (String, a)
inExDir files act = do
  tmp <- getTemporaryDirectory
  bracket (newDir tmp) removeDirectoryRecursive $ \d -> withCurrentDirectory d $ do
    createDirectory "ex"
    mapM_ (\(name, s) -> writeFile ("ex/" ++ name) s) files
    hFlush stdout
    saved <- hDuplicate stdout
    a <- withFile "out" WriteMode $ \h -> do
      hDuplicateTo h stdout
      act `finally` (hFlush stdout >> hDuplicateTo saved stdout >> hClose saved)
    out <- readFile' "out"
    return (out, a)
  where
    newDir tmp = do
      (f, h) <- openTempFile tmp "parsec-traced-run"
      hClose h >> removeFile f >> createDirectory f
      return f

------------------------------------------------------------------------------
-- Properties

properties :: QC -> [TestTree]
properties qc =
  [ prop "tracing changes no result" $ \(Case p s) withTokens (Small k) ->
      let plain = runParser (withRest p) 0 "" s
          o = TraceOptions { traceTokens = withTokens, traceCap = k }
          (traced, _) = runParserTraced o (withRest p) 0 "" s
      in counterexample (show traced) (show traced === show plain)
  , prop "the trace is what the model predicts" $ \(Case p s) ->
      let (res, r) = trP p s
          (wantEvs, want) = model p (0, "") 0 s []
          gotEvs = [ (evKind e, evLabel e, evAt e, endOf e, evDepth e)
                   | e <- traceEvents r, not (evToken e) ]
          got = case res of
            Left _ -> Nothing
            Right _ -> Just (traceConsumed r, traceSpans r)
          wantRes = case want of
            RErr _ -> Nothing
            ROk _ end _ sps -> Just (end, reverse sps)
      in counterexample ("events: " ++ show gotEvs) $
         conjoin [ gotEvs === wantEvs
                 , fmap (fmap (map spanTuple)) got === wantRes ]
  , prop "the offset is the code points consumed" $ \(Case p s) ->
      let (res, r) = trP p s
      in case res of
           Right (_, rest) -> traceConsumed r === length s - length rest
           Left err -> traceConsumed r === errorOffset err
  , prop "spans nest, in order, inside the input, each with its ok event" $ \(Case p s) ->
      let (res, r) = trP p s
          ok = either (const False) (const True) res
      in cover 40 ok "parsed"
       $ cover 5 (ok && any ((> 0) . spanDepth) (traceSpans r)) "nested spans"
       $ cover 10 (any ((`elem` [EvRewind, EvCommit]) . evKind) (traceEvents r)) "rewind or commit"
       $ not (traceTruncated r) ==> case res of
           Left _ -> traceSpans r === []
           Right _ -> spanProblems r === []
  , prop "label events bracket, with depth the nesting level" $ \(Case p s) withTokens ->
      let o = defaultTraceOptions { traceTokens = withTokens }
          (_, r) = runParserTraced o (withRest p) 0 "" s
      in not (traceTruncated r) ==> bracketProblems (traceEvents r) === []
  , prop "the cap keeps the first events and the first spans" $ \(Case p s) (Positive k) withTokens ->
      let o = TraceOptions { traceTokens = withTokens, traceCap = k }
          (_, r) = runParserTraced o (withRest p) 0 "" s
          (_, full) = runParserTraced o { traceCap = 2000 } (withRest p) 0 "" s
          dropped = length (traceEvents full) > k || length (traceSpans full) > k
      in conjoin
           [ traceEvents r === take k (traceEvents full)
           , traceSpans r === take k (traceSpans full)
           , counterexample "dropped but not marked truncated" (not dropped || traceTruncated r)
           , counterexample "spans differ though nothing was dropped"
               (traceTruncated r || traceSpans r == traceSpans full)
           ]
  ]
  where
    prop name f = testCase name (check qc f)

------------------------------------------------------------------------------
-- The model: what each random parser does, worked out directly from
-- parsec's documented behaviour (consumed or empty, ok or error), and the
-- trace that behaviour must produce. A failure's end is left out: it is
-- the error's offset, which depends on how parsec merges errors.

type MSpan = (String, Int, Int, Int)
type MEvent = (EventKind, String, Int, Maybe Int, Int)

-- | Ok: consumed, offset after, input left, spans (newest first).
-- Error: consumed.
data Res = ROk Bool Int String [MSpan] | RErr Bool

spanTuple :: Span -> MSpan
spanTuple sp = (spanName sp, spanStart sp, spanEnd sp, spanDepth sp)

endOf :: Event -> Maybe Int
endOf e
  | evKind e `elem` [EvEnter, EvOk] = Just (evEnd e)
  | otherwise = Nothing

-- | @model p (depth, innermost label) offset input spans@
model :: P -> (Int, String) -> Int -> String -> [MSpan] -> ([MEvent], Res)
model p ctx@(d, lab) off inp sps = case p of
  Chr c -> lbl (show [c]) (\_ -> sat (== c))
  AnyC -> sat (const True)
  Str str
    | str `isPrefixOf` inp -> ([], ROk True (off + length str) (drop (length str) inp) sps)
    | take 1 str == take 1 inp -> ([], RErr True)
    | otherwise -> ([], RErr False)
  Str' str
    | str `isPrefixOf` inp -> model (Str str) ctx off inp sps
    | otherwise -> ([], RErr False)
  TokU c -> sat (== c)
  Fail -> ([], RErr False)
  Unexp _ -> ([], RErr False)
  Pure -> ([], ROk False off inp sps)
  GetPos -> ([], ROk False off inp sps)
  Lbl name q -> lbl name (\ctx' -> model q ctx' off inp sps)
  -- labels: the names joined by " or "; none, or all empty, is no label
  Lbls names q -> case intercalate " or " (filter (not . null) names) of
    "" -> model q ctx off inp sps
    name -> lbl name (\ctx' -> model q ctx' off inp sps)
  Seq a b -> case model a ctx off inp sps of
    (e1, RErr c) -> (e1, RErr c)
    (e1, ROk c1 o1 i1 s1) -> case model b ctx o1 i1 s1 of
      (e2, ROk c2 o2 i2 s2) -> (e1 ++ e2, ROk (c1 || c2) o2 i2 s2)
      (e2, RErr c2) -> (e1 ++ e2, RErr (c1 || c2))
  Alt a b -> case model a ctx off inp sps of
    (e1, RErr True) -> (e1 ++ [choiceEv EvCommit], RErr True)
    (e1, RErr False) -> let (e2, r2) = model b ctx off inp sps in (e1 ++ e2, r2)
    ok -> ok
  Try q -> case model q ctx off inp sps of
    (e, RErr True) -> (e ++ [choiceEv EvRewind], RErr False)
    r -> r
  Opt q -> model (Alt q Pure) ctx off inp sps
  Many q -> manyLoop q False off inp sps []
  Many1 q -> model (Seq q (Many q)) ctx off inp sps
  -- sepBy a b = sepBy1 a b <|> return []; sepBy1 a b = a, then many (b >> a)
  SepBy a b -> model (Alt (Seq a (Many (Seq b a))) Pure) ctx off inp sps
  -- eof = notFollowedBy anyToken <?> "end of input"
  Eof -> model (Lbl "end of input" (NotF AnyC)) ctx off inp sps
  Look q -> case model q ctx off inp sps of
    (e, ROk {}) -> (e, ROk False off inp sps)
    r -> r
  -- notFollowedBy q = try (do { c <- try q; unexpected (show c) } <|> return ())
  NotF q -> case model q ctx off inp sps of
    (e, ROk True _ _ _) -> (e ++ [choiceEv EvCommit, choiceEv EvRewind], RErr False)
    (e, ROk False _ _ _) -> (e, ROk False off inp sps)
    (e, RErr True) -> (e ++ [choiceEv EvRewind], ROk False off inp sps)
    (e, RErr False) -> (e, ROk False off inp sps)
  where
    choiceEv k = (k, lab, off, Nothing, d)
    sat f = case inp of
      x : xs | f x -> ([], ROk True (off + 1) xs sps)
      _ -> ([], RErr False)
    lbl name inner =
      let (e, r) = inner (d + 1, name)
          at k end = (k, name, off, end, d)
      in case r of
           ROk c o i s' -> ( at EvEnter (Just off) : e ++ [at EvOk (Just o)]
                           , ROk c o i ((name, off, o, d) : s') )
           RErr True -> (at EvEnter (Just off) : e ++ [at EvFailConsumed Nothing], RErr True)
           RErr False -> (at EvEnter (Just off) : e ++ [at EvFailEmpty Nothing], RErr False)
    manyLoop q c o i s acc = case model q ctx o i s of
      (e, ROk True o' i' s') -> manyLoop q True o' i' s' (acc ++ e)
      (_, ROk False _ _ _) -> error "model: many of a parser that accepts the empty string"
      (e, RErr False) -> (acc ++ e, ROk c o i s)
      (e, RErr True) -> (acc ++ e, RErr True)

-- | Spans in finishing order: each label's children (depth + 1) finish
-- before it and lie inside it, in input order; spans at the same depth
-- are in input order; all lie inside the consumed input; each has its
-- 'Ok' event.
spanProblems :: TraceResult -> [String]
spanProblems r = go [] (traceSpans r) ++ outside ++ noOk
  where
    end = traceConsumed r
    outside = [ "outside the input: " ++ show sp
              | sp <- traceSpans r
              , spanStart sp < 0 || spanStart sp > spanEnd sp || spanEnd sp > end ]
    oks = [ (evLabel e, evAt e, evEnd e, evDepth e)
          | e <- traceEvents r, evKind e == EvOk, not (evToken e) ]
    noOk = [ "no ok event: " ++ show sp
           | sp <- traceSpans r
           , (spanName sp, spanStart sp, spanEnd sp, spanDepth sp) `notElem` oks ]
    -- pending: spans not yet claimed by a parent, newest first
    go pending [] = [ "unclaimed span below depth 0: " ++ show sp
                    | sp <- pending, spanDepth sp /= 0 ] ++ inOrder (reverse pending)
    go pending (sp : rest) =
      let d = spanDepth sp
          (kids, others) = span (\q -> spanDepth q > d) pending
          bad = [ "child of the wrong depth: " ++ show q ++ " under " ++ show sp
                | q <- kids, spanDepth q /= d + 1 ]
             ++ [ "child outside its parent: " ++ show q ++ " under " ++ show sp
                | q <- kids, spanStart q < spanStart sp || spanEnd q > spanEnd sp ]
             ++ inOrder (reverse kids)
             ++ [ "overlaps an earlier sibling: " ++ show sp
                | q : _ <- [others], spanDepth q == d, spanEnd q > spanStart sp ]
      in bad ++ go (sp : others) rest
    inOrder xs = [ "siblings out of order: " ++ show a ++ ", " ++ show b
                 | (a, b) <- zip xs (drop 1 xs), spanEnd a > spanStart b ]

-- | EvEnter opens a label; EvOk, EvFailEmpty or EvFailConsumed closes the newest
-- open one, with the same label, start and depth. Depth is the number of
-- labels open. EvRewind and EvCommit name the newest open label. Token events
-- are at the current depth. Everything opened is closed.
bracketProblems :: [Event] -> [String]
bracketProblems = go []
  where
    go open [] = [ "never closed: " ++ show e | e <- open ]
    go open (e : rest)
      | evAt e > evEnd e && evKind e /= EvEnter = ("ends before it starts: " ++ show e) : go open rest
      | evToken e =
          [ "token event at the wrong depth: " ++ show e | evDepth e /= length open ]
          ++ go open rest
      | otherwise = case evKind e of
          EvEnter ->
            [ "enter at the wrong depth: " ++ show e | evDepth e /= length open ]
            ++ [ "enter before its parent's start: " ++ show e
               | o : _ <- [open], evAt e < evAt o ]
            ++ go (e : open) rest
          k | k `elem` [EvRewind, EvCommit] ->
            [ "choice event at the wrong depth or label: " ++ show e
            | evDepth e /= length open || evLabel e /= maybe "" evLabel (headMay open) ]
            ++ go open rest
          _ -> case open of
            o : open'
              | evLabel o == evLabel e && evAt o == evAt e && evDepth o == evDepth e ->
                  go open' rest
            _ -> ("closes nothing open: " ++ show e) : go open rest
    headMay xs = case xs of { x : _ -> Just x; [] -> Nothing }

