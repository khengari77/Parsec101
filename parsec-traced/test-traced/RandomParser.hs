-- Parsec101: random parsers for the QuickCheck properties of
-- parsec-traced, and the QuickCheck settings they run with.
--
-- A 'P' is a parser written as data, so that QuickCheck can generate and
-- shrink it. Parsers.inc turns it into a real parser; Trace.hs also has a
-- model of what it does.
--
-- P101_QC_SCALE multiplies the number of cases each property runs (default
-- 1); its coverage is checked in a run of its own after that ('check').
-- P101_QC_SEED fixes the seed (CI sets it on pull requests); without it a
-- seed is drawn at random. A failure prints the seed, so it can be replayed.
module RandomParser
  ( P (..), alphabet, labelNames, genP, genC, shrinkP
  , Case (..)
  , QC, qcSettings, check
  ) where

import Control.Monad (unless)
import System.Environment (lookupEnv)
import Test.QuickCheck
import Test.QuickCheck.Random (mkQCGen)
import Test.Tasty.HUnit (Assertion, assertFailure)
import Text.Read (readMaybe)

data P
  = Chr Char | Str String | AnyC
  | Str' String     -- ^ string': fails without consuming
  | TokU Char       -- ^ tokenPrimEx, counting tokens in the user state
  | Lbl String P | Lbls [String] P | Seq P P | Alt P P | Try P
  | Many P | Many1 P | SepBy P P | Opt P | Look P | NotF P
  | Eof | Unexp String | GetPos
  | Fail | Pure
  deriving (Show)

alphabet :: String
alphabet = "ab😀ب\n\t"

labelNames :: [String]
labelNames = ["x", "y", "عدد", "😀"]

genP :: Int -> Gen P
genP n
  | n <= 1 = leaf
  | otherwise = frequency
      [ (3, leaf)
      , (5, Lbl <$> elements labelNames <*> sub)
      , (3, Seq <$> sub <*> sub)
      , (3, Alt <$> sub <*> sub)
      , (2, Try <$> sub)
      , (2, Many <$> genC (n `div` 2))
      , (1, Many1 <$> genC (n `div` 2))
      , (1, SepBy <$> genC (n `div` 2) <*> genC (n `div` 4))
      , (1, Lbls <$> resize 3 (listOf (elements ("" : labelNames))) <*> sub)
      , (1, Opt <$> sub)
      , (1, Look <$> sub)
      , (1, NotF <$> sub)
      ]
  where
    sub = genP (n `div` 2)
    leaf = frequency
      [ (4, Chr <$> elements alphabet)
      , (2, Str <$> resize 3 (listOf1 (elements alphabet)))
      , (1, Str' <$> resize 3 (listOf1 (elements alphabet)))
      , (1, TokU <$> elements alphabet)
      , (1, pure AnyC), (1, pure Fail), (1, pure Pure)
      , (1, pure Eof), (1, Unexp <$> elements labelNames), (1, pure GetPos) ]

-- | Parsers that consume whenever they succeed: 'many' calls 'error' on a
-- parser that succeeds without consuming.
genC :: Int -> Gen P
genC n
  | n <= 1 = cleaf
  | otherwise = frequency
      [ (3, cleaf)
      , (2, Lbl <$> elements labelNames <*> genC (n `div` 2))
      , (2, Seq <$> genC (n `div` 2) <*> genP (n `div` 2))
      , (2, Seq <$> genP (n `div` 2) <*> genC (n `div` 2))
      , (2, Alt <$> genC (n `div` 2) <*> genC (n `div` 2))
      , (1, Try <$> genC (n `div` 2))
      , (1, Many1 <$> genC (n `div` 2))
      ]
  where
    cleaf = oneof
      [ Chr <$> elements alphabet
      , Str <$> resize 3 (listOf1 (elements alphabet))
      , Str' <$> resize 3 (listOf1 (elements alphabet))
      , TokU <$> elements alphabet
      , pure AnyC ]

shrinkP :: P -> [P]
shrinkP p = case p of
  Lbl l q -> q : [Lbl l q' | q' <- shrinkP q]
  Lbls ls q -> q : [Lbls ls q' | q' <- shrinkP q]
  Many1 q -> q : map Many1 (shrinkP q)
  SepBy a b -> [Many1 a] ++ [SepBy a' b | a' <- shrinkP a] ++ [SepBy a b' | b' <- shrinkP b]
  Seq a b -> [a, b] ++ [Seq a' b | a' <- shrinkP a] ++ [Seq a b' | b' <- shrinkP b]
  Alt a b -> [a, b] ++ [Alt a' b | a' <- shrinkP a] ++ [Alt a b' | b' <- shrinkP b]
  Try q -> q : map Try (shrinkP q)
  Opt q -> q : map Opt (shrinkP q)
  Look q -> q : map Look (shrinkP q)
  NotF q -> q : map NotF (shrinkP q)
  Many _ -> [Pure]
  _ -> []

data Case = Case P String

instance Show Case where
  show (Case p s) = show p ++ " on " ++ show s

instance Arbitrary Case where
  arbitrary = sized $ \n -> Case <$> genP (min 48 (n + 8)) <*> resize 10 (listOf (elements alphabet))
  shrink (Case p s) = [Case p' s | p' <- shrinkP p] ++ [Case p s' | s' <- shrinkList (const []) s]

------------------------------------------------------------------------------
-- QuickCheck settings

-- | The number of cases per property, and the seed.
data QC = QC Int Int

-- | Reads P101_QC_SCALE and P101_QC_SEED; @base@ cases per property at scale 1.
qcSettings :: Int -> IO QC
qcSettings base = do
  qcScale <- maybe 1 (max 1) . (>>= readMaybe) <$> lookupEnv "P101_QC_SCALE"
  given <- (>>= readMaybe) <$> lookupEnv "P101_QC_SEED"
  qcSeed <- maybe (generate (choose (0, maxBound :: Int))) return given
  return (QC (base * qcScale) qcSeed)

-- | Runs a property for exactly the number of cases in 'QC', then checks
-- its coverage (its 'cover' lines) in a second run; a failure names the
-- seed.
--
-- The two are separate because 'checkCoverage' doesn't stop at
-- 'maxSuccess': it goes on until QuickCheck is statistically sure the
-- coverage holds (or that it doesn't). So the count is the first run's,
-- exactly, and the coverage run (from 100 cases, as many more as the
-- statistics need) doesn't depend on P101_QC_SCALE.
check :: Testable p => QC -> p -> Assertion
check (QC n qcSeed) f = do
  let args = stdArgs { maxSuccess = n, chatty = False, replay = Just (mkQCGen qcSeed, 0) }
      replayWith = "\nreplay with P101_QC_SEED=" ++ show qcSeed
  res <- quickCheckWithResult args f
  unless (isSuccess res) $ assertFailure (output res ++ replayWith)
  unless (numTests res == n) $
    assertFailure ("ran " ++ show (numTests res) ++ " cases, not the " ++ show n ++ " asked for")
  cov <- quickCheckWithResult args { maxSuccess = 100 } (checkCoverage f)
  unless (isSuccess cov) $ assertFailure ("coverage run: " ++ output cov ++ replayWith)
