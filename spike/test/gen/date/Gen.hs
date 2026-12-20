module Gen (genValid, alphabet) where

import Test.QuickCheck

-- Inputs the date grammar accepts: dates separated by whitespace.
genValid :: Gen String
genValid = do
  n <- choose (0, 6)
  ds <- vectorOf n date
  seps <- vectorOf n ws
  lead <- ws
  return (lead ++ concat (zipWith (++) ds seps))
  where
    date = do
      y <- digits 4; m <- digits 2; d <- digits 2
      return (y ++ "-" ++ m ++ "-" ++ d)
    digits k = vectorOf k (elements ['0' .. '9'])
    ws = do
      k <- choose (0, 3)
      vectorOf k (elements " \n\t\r")

-- Characters mutations draw from: the grammar's own, plus a few that are not.
alphabet :: String
alphabet = "0123456789-/ \n\tx" ++ "\x0628\x0663\x1F600\xE9" ++ "\xA0\x2003"
