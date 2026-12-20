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
number = do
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
