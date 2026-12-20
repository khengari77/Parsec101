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

number :: Gen String
number = frequency [(9, anyNumber), (1, elements edges)]
  where
    -- Where Double rounding goes wrong first: subnormals and the step to 0,
    -- around the smallest normal, the step to Infinity, ties at 2^53,
    -- negative zero, and exponents too big for a 32-bit Int.
    edges =
      [ "5e-324", "2.4703282292e-324", "2.4703282293e-324", "1e-323"
      , "2.2250738585072011e-308", "2.2250738585072014e-308"
      , "1.7976931348623157e308", "1.7976931348623158e308", "1.7976931348623159e308"
      , "9007199254740993", "9007199254740995", "9007199254740993.0000000001"
      , "-0", "-1e-999", "1e999", "0e999", "1e4294967296", "1e-2147483649" ]

anyNumber :: Gen String
anyNumber = do
  sign <- elements ["", "-"]
  int <- oneof [return "0", do d <- elements "123456789"; ds <- listOf (elements ['0' .. '9']); return (d : take 12 ds)]
  frac <- oneof [return "", do ds <- listOf1 (elements ['0' .. '9']); return ('.' : take 10 ds)]
  ex <- oneof [return "", do e <- elements "eE"; s <- elements ["", "+", "-"]; ds <- listOf1 (elements ['0' .. '9']); return (e : s ++ take 3 ds)]
  return (sign ++ int ++ frac ++ ex)

str :: Gen String
str = do
  parts <- listOf (frequency
    [ (8, (: []) <$> elements (['a' .. 'z'] ++ " ._@" ++ "\x0628\x0627\x1F600\xE9"))
    , (1, elements ["\\n", "\\t", "\\\"", "\\\\", "\\/", "\\b", "\\f", "\\r"])
    , (1, ("\\u" ++) <$> vectorOf 4 (elements "0123456789abcdefABCDEF")) ])
  return ("\"" ++ concat parts ++ "\"")

ws :: Gen String
ws = do k <- choose (0, 2); vectorOf k (elements " \n\t\r")

alphabet :: String
alphabet = "{}[],:\"\\0123456789.eE+-truefalsn @\n" ++ "\x0628\x1F600"
