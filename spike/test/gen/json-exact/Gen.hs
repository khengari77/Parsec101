-- As test/gen/json, but numbers are integers or have at most 6 significant
-- digits and a small exponent, which MicroHs b71de37 reads exactly. This
-- lets the rest of the JSON grammar be checked past the known read :: Double
-- difference (docs/phase0-results.md).
module Gen (genValid, alphabet) where

import Test.QuickCheck
import Data.List (intercalate)

-- Random JSON text, with random whitespace, escapes and number forms.
genValid :: Gen String
genValid = do
  v <- sized (\n -> value (min n 4))
  a <- ws; b <- ws
  return (a ++ v ++ b)

value :: Int -> Gen String
value d = frequency $
  [ (1, return "null"), (1, return "true"), (1, return "false")
  , (3, number), (3, str) ] ++
  (if d <= 0 then [] else
  [ (2, do xs <- listOf' (value (d - 1)); sepd "[" "]" xs)
  , (2, do ks <- listOf' str; vs <- vectorOf (length ks) (value (d - 1))
           ps <- sequence [ do a <- ws; b <- ws; return (k ++ a ++ ":" ++ b ++ v) | (k, v) <- zip ks vs ]
           sepd "{" "}" ps) ])
  where listOf' g = do k <- choose (0, 4); vectorOf k g

sepd :: String -> String -> [String] -> Gen String
sepd o c xs = do
  w <- ws
  return (o ++ w ++ intercalate ("," ++ w) xs ++ w ++ c)

-- Mostly up to 99999.9 with a small exponent of either sign; one in four
-- below 1 (0.05, -0.0, 5e-2), where GHC's show changes form ("5.0e-2",
-- "-0.0"), so a MicroHs show that differs there can't slip through (review
-- B of PR 13). All have at most 6 significant digits.
number :: Gen String
number = frequency [(3, general), (1, small)]
  where
    general = do
      sign <- elements ["", "-"]
      int <- show <$> (choose (0, 99999) :: Gen Int)
      frac <- oneof [return "", do ds <- vectorOf 1 (elements ['0' .. '9']); return ('.' : ds)]
      ex <- oneof [return "", do e <- elements "eE"; s <- elements ["", "+", "-"]; d <- elements "0123"; return (e : s ++ [d])]
      return (sign ++ int ++ frac ++ ex)
    small = do
      sign <- elements ["", "-"]
      body <- oneof
        [ elements ["0", "0.0", "0.5", "0.1", "0.25"]
        , do zs <- choose (0, 3); d <- choose (1, 999) :: Gen Int
             return ("0." ++ replicate zs '0' ++ show d)
        , do d <- choose (1, 99) :: Gen Int; e <- elements "eE"; x <- elements "1234"
             return (show d ++ [e, '-', x]) ]
      return (sign ++ body)

str :: Gen String
str = do
  parts <- listOf (frequency
    [ (8, (: []) <$> elements (['a' .. 'z'] ++ " ._@" ++ "\x0628\x0627\x1F600\xE9" ++ "\xA0\x2003" ++ ['0' .. '9']))
    , (1, elements ["\\n", "\\t", "\\\"", "\\\\", "\\/", "\\b", "\\f", "\\r"])
    , (1, ("\\u" ++) <$> vectorOf 4 (elements "0123456789abcdefABCDEF")) ])
  return ("\"" ++ concat parts ++ "\"")

ws :: Gen String
ws = do k <- choose (0, 2); vectorOf k (elements " \n\t\r")

alphabet :: String
alphabet = "{}[],:\"\\0123456789.eE+-truefalsn @\n" ++ "\x0628\x1F600" ++ "\xA0\x2003"
