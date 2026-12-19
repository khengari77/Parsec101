module Gen (genValid, alphabet) where

import Test.QuickCheck
import Data.List (intercalate)

-- Comma-separated naturals, about half of them at or above 2^31, where a
-- 32-bit Int wraps and GHC's 64-bit Int doesn't.
genValid :: Gen String
genValid = do
  k <- choose (1, 5)
  ns <- vectorOf k (frequency [(1, small), (1, big)])
  return (intercalate ", " (map show ns))
  where
    small = choose (0, 2 ^ (31 :: Int) - 1) :: Gen Integer
    big = choose (2 ^ (31 :: Int), 10 ^ (12 :: Int)) :: Gen Integer

alphabet :: String
alphabet = "0123456789, x"
