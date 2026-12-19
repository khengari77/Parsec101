-- As test/gen/expr, but float literals have exactly one fraction digit and
-- no exponent, which MicroHs b71de37 computes to the same Double as GHC.
-- This lets the rest of the grammar be checked past the known Double
-- difference (docs/phase0-results.md).
module Gen (genValid, alphabet) where

import Test.QuickCheck
import Data.List (intercalate)

-- Random programs in the expression grammar: statements separated by ';',
-- with comments, string escapes, operators, lambdas, let, if and indexing.
genValid :: Gen String
genValid = do
  k <- choose (0, 4)
  ss <- vectorOf k (sized (\n -> stmt (min n 4)))
  w <- ws
  -- A trailing ';' only after at least one statement: ";" alone doesn't parse.
  trailing <- if k > 0 then elements ["", ";"] else return ""
  return (w ++ intercalate (";" ++ w) ss ++ trailing ++ w)

stmt :: Int -> Gen String
stmt d = oneof
  [ expr d
  , do n <- ident; ps <- listOf' ident; e <- expr d
       return ("def " ++ unwords (n : ps) ++ " = " ++ e) ]

expr :: Int -> Gen String
expr d
  | d <= 0 = atom 0
  | otherwise = frequency
      [ (3, atom d)
      , (3, do a <- expr (d - 1); o <- op; b <- expr (d - 1); w1 <- ws; w2 <- ws
               return (a ++ w1 ++ o ++ w2 ++ b))
      , (1, do o <- elements ["-", "!"]; e <- atom (d - 1); return (o ++ e))
      , (1, do f <- atom (d - 1); as <- listOf1' (atom (d - 1)); return (unwords (f : as)))
      , (1, do ps <- listOf1' ident; e <- expr (d - 1); return ("\\" ++ unwords ps ++ " -> " ++ e))
      , (1, do c <- expr (d - 1); t <- expr (d - 1); e <- expr (d - 1)
               return ("if " ++ c ++ " then " ++ t ++ " else " ++ e))
      , (1, do n <- ident; a <- expr (d - 1); b <- expr (d - 1)
               return ("let " ++ n ++ " = " ++ a ++ " in " ++ b))
      , (1, do e <- atom (d - 1); i <- expr (d - 1); return (e ++ "[" ++ i ++ "]")) ]

atom :: Int -> Gen String
atom d = frequency $
  [ (3, nat), (2, float), (2, ident), (2, str), (1, elements ["true", "false"]) ] ++
  (if d <= 0 then [] else
  [ (1, do e <- expr (d - 1); return ("(" ++ e ++ ")"))
  , (1, do es <- listOf' (expr (d - 1)); return ("[" ++ intercalate ", " es ++ "]")) ])

op :: Gen String
op = elements ["+", "-", "*", "/", "^", "++", "==", "/=", "<", "<=", ">", ">=", "&&", "||"]

nat :: Gen String
nat = oneof
  [ show <$> (choose (0, 100000) :: Gen Integer)
  , show <$> (choose (0, 10 ^ (30 :: Int)) :: Gen Integer)
  , ("0x" ++) <$> listOf1 (elements "0123456789abcdefABCDEF")
  , ("0o" ++) <$> listOf1 (elements "01234567") ]

-- Mostly up to 9999.9; one in three below 1 or with a negative exponent
-- (0.05, 5.0e-2), where GHC's show changes form (review B of PR 13). All
-- have at most 6 significant digits.
float :: Gen String
float = frequency [(2, plain), (1, small)]
  where
    plain = do
      i <- show <$> (choose (0, 9999) :: Gen Int)
      f <- vectorOf 1 (elements ['0' .. '9'])
      return (i ++ "." ++ f)
    small = oneof
      [ elements ["0.0", "0.5", "0.1", "0.25"]
      , do zs <- choose (0, 3); d <- choose (1, 999) :: Gen Int
           return ("0." ++ replicate zs '0' ++ show d)
      , do d <- choose (1, 99) :: Gen Int; f <- elements ['0' .. '9']; e <- elements "eE"; x <- elements "1234"
           return (show d ++ "." ++ [f, e, '-', x]) ]

ident :: Gen String
ident = do
  c <- elements (['a' .. 'z'] ++ "_")
  cs <- listOf (elements (['a' .. 'z'] ++ ['0' .. '9'] ++ "_'"))
  let s = c : take 6 cs
  return (if s `elem` reservedWords then s ++ "x" else s)
  where reservedWords = ["let", "in", "if", "then", "else", "true", "false", "def"]

str :: Gen String
str = do
  parts <- listOf (frequency
    [ (8, (: []) <$> elements (['a' .. 'z'] ++ " " ++ "\x0628\x1F600" ++ "\xA0" ++ ['0' .. '9']))
    , (1, elements ["\\n", "\\t", "\\\"", "\\\\", "\\65", "\\x41", "\\&", "\\^A", "\\NUL"]) ])
  return ("\"" ++ concat parts ++ "\"")

ws :: Gen String
ws = do
  k <- choose (0, 2)
  parts <- vectorOf k (frequency [(6, elements [" ", "\n", "\t"]), (1, return " -- note\n"), (1, return "{- a {- nested -} block -}")])
  return (concat parts)

listOf', listOf1' :: Gen a -> Gen [a]
listOf' g = do k <- choose (0, 3); vectorOf k g
listOf1' g = do k <- choose (1, 3); vectorOf k g

alphabet :: String
alphabet = "+-*/^<>=!&|.\\()[];,\"'0123456789abxyz_ \n{}" ++ "\x0628\x1F600" ++ "\xA0\x2003"
