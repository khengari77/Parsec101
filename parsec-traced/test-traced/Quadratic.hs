{-# OPTIONS_GHC -fno-full-laziness #-}
-- Parsec101: issue 171 (a parse that was quadratic in the input length) as a
-- check that does not depend on how fast the machine is. Upstream's
-- test/issue171.hs asserts the parse takes under 200 ms of CPU, which fails
-- on slower machines. This one times the same parse at n and 4n. Linear work
-- would give a ratio of 4; garbage collection of the growing result makes it
-- 4 to 7 here. The quadratic bug gives about 16: put back (compareErrorPos
-- comparing whole SourcePos values, source names included), it measured
-- 15 to 17. So a run at 4n passes within 10 times the time at n; the test
-- fails when three runs are over 10, or one is over 13 (the bug then fails
-- in under a minute instead of three).
-- -fno-full-laziness keeps GHC from sharing one parse between the runs.
module Main (main) where

import Control.DeepSeq (force)
import Control.Exception (evaluate)
import System.CPUTime (getCPUTime)
import System.Environment (getArgs)
import System.Exit (exitFailure)
import Text.Printf (printf)

import Text.Parsec
import Text.Parsec.String (Parser)

parser :: Parser [String]
parser = many (char 'a' <|> char 'b') `sepBy` char ' '

-- The input is also the SourceName, as in issue171.hs: the bug compared
-- source names, which here are as long as the input.
{-# NOINLINE run #-}
run :: String -> Either String [String]
run s = either (Left . show) Right (parse parser s s)

input :: Int -> IO String
input n = evaluate (force (concat (replicate n "a ")))

-- CPU time of one parse, in milliseconds.
timeOnce :: String -> IO Double
timeOnce s = do
  t0 <- getCPUTime
  r <- evaluate (force (run s))
  t1 <- getCPUTime
  case r of
    Left e -> putStrLn ("parse failed: " ++ e) >> exitFailure
    Right _ -> return (fromIntegral (t1 - t0) / 1e9)

main :: IO ()
main = do
  args <- getArgs
  let n = case args of [a] -> read a; _ -> 10000 :: Int
  _ <- timeOnce =<< input (n `div` 10) -- warm-up
  small <- input n
  t1 <- minimum <$> mapM (const (timeOnce small)) [1 .. 5 :: Int]
  big <- input (4 * n)
  let try4 :: Int -> IO ()
      try4 k = do
        t4 <- timeOnce big
        let ratio = t4 / max 1e-3 t1
        printf "n=%d: %.1f ms, 4n: %.1f ms, ratio %.2f (limit 10)\n" n t1 t4 ratio
        if ratio <= 10 then putStrLn "ok"
        else if ratio > 13 || k >= 3
          then putStrLn "FAIL: the parse grows faster than linearly" >> exitFailure
          else try4 (k + 1)
  try4 1
