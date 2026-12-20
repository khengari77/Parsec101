{-# LANGUAGE PackageImports #-}
-- Parsec101: the fork against upstream parsec 3.1.18.0.
--
-- The same parsers (Parsers.inc) are compiled against both packages: Up.hs
-- against upstream, Fork.hs against parsec-traced. For random inputs they
-- must print the same thing: the result, the input left, the end position
-- and the user state; or the error's position, each of its messages, and
-- its rendering. The fork's traced run must too,
-- whatever the trace options, so tracing changes no result either.
--
--   * random parsers (RandomParser.P): labels (one, several, empty), try,
--     choice, many, many1, sepBy, option, lookAhead, notFollowedBy, eof,
--     string', unexpected, fail, a token parser that updates the user state,
--     getPosition, on input with newlines, tabs, an emoji and Arabic; the
--     end position and user state are compared too;
--   * the same parsers over Reader and Either, under local and catchError;
--   * an expression grammar over Text.Parsec.Token and Text.Parsec.Expr,
--     on valid expressions, mutations of them, and random fragments.
module Main (main) where

import Test.QuickCheck
import Test.Tasty (defaultMain, testGroup)
import Test.Tasty.HUnit (testCase)
import "parsec-traced" Text.Parsec.Trace

import qualified Fork
import RandomParser
import qualified Up

main :: IO ()
main = do
  qc <- qcSettings 1000
  defaultMain $ testGroup "parsec-traced against upstream parsec 3.1.18.0"
    [ testCase "random parsers: same result or same error" $ check qc $
        \(Case p s) ->
          let up = Up.runShown p s
          in cover 30 (take 5 up == "Right") "parsed" $
             cover 30 (take 4 up == "Left") "failed" $
             counterexample ("upstream: " ++ up) (Fork.runShown p s === up)
    , testCase "random parsers, traced: same result or same error" $ check qc $
        \(Case p s) withTokens (Small k) ->
          let o = TraceOptions { traceTokens = withTokens, traceCap = k }
          in Fork.shownResult (fst (runParserTraced o (Fork.withAll p) 0 "" s)) === Up.runShown p s
    , testCase "random parsers over Reader and Either: same result or same error" $ check qc $
        \(Case p s) -> Fork.monadShown p s === Up.monadShown p s
    , testCase "expressions (Token, Expr): same result or same error" $ check qc $
        forAll genExprInput $ \s ->
          let up = Up.exprShown s
          in cover 20 (take 5 up == "Right") "parsed" $
             cover 20 (take 4 up == "Left") "failed" $
             counterexample ("upstream: " ++ up) (Fork.exprShown s === up)
    , testCase "expressions, traced: same result or same error" $ check qc $
        forAll genExprInput $ \s withTokens ->
          let o = defaultTraceOptions { traceTokens = withTokens }
          in Fork.shownResult (fst (runParserTraced o Fork.expr () "" s)) === Up.exprShown s
    ]

------------------------------------------------------------------------------
-- Expression inputs

genExprInput :: Gen String
genExprInput = frequency
  [ (4, genExpr 4)
  , (3, genExpr 4 >>= mutate)
  , (1, concat <$> resize 12 (listOf (elements Fork.exprFragments))) ]

-- | A valid expression, with random spacing and comments.
genExpr :: Int -> Gen String
genExpr n = (++) <$> sp <*> go n
  where
    go k
      | k <= 0 = atom
      | otherwise = frequency
          [ (3, atom)
          , (3, (\a o b -> a ++ o ++ b) <$> go (k - 1) <*> op <*> go (k - 1))
          , (1, (\a -> "(" ++ a ++ ")") <$> go (k - 1) >>= spaced)
          , (1, ("-" ++) <$> go (k - 1))
          , (1, (\xs -> "[" ++ joinC xs ++ "]") <$> resize 3 (listOf (go (k - 1))) >>= spaced)
          ]
    atom = elements ["1", "23", "4.5", "6e2", "0x1F", "x", "y1", "\"s\"", "'c'", "\"\\n\""] >>= spaced
    op = elements ["+", "-", "*", "/", "=="] >>= spaced
    spaced t = (t ++) <$> sp
    sp = concat <$> resize 2 (listOf (elements [" ", "\n", "\t", "-- c\n", "{- c -}"]))
    joinC [] = ""
    joinC [x] = x
    joinC (x : xs) = x ++ "," ++ joinC xs

-- | Insert, delete or replace a fragment, one to three times.
mutate :: String -> Gen String
mutate s0 = choose (1, 3 :: Int) >>= go s0
  where
    go s 0 = return s
    go s k = do
      i <- choose (0, length s)
      f <- elements Fork.exprFragments
      s' <- elements [take i s ++ f ++ drop i s, take i s ++ drop (i + 1) s, take i s ++ f ++ drop (i + 1) s]
      go s' (k - 1)
