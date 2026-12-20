-- Parsec101: the fork runs in constant space, as upstream does.
--
-- Each parser runs over a long input that is made as it is read, so only a
-- leak keeps it: one choice, try or label that holds on to the state it
-- started from keeps all of the input after it alive. GHC's peak live heap
-- (max_live_bytes, from +RTS -T) must stay under a bound far below the
-- input's size. Upstream peaks at about 44 KB on these; the leaks the
-- review found peaked at 160 MB or more on 10M characters.
--
-- The untraced cases run first: the peak is over the whole run, so a leak
-- is reported at the first case that has it. The traced cases use the
-- default cap, which bounds the events and spans kept.
module Main (main) where

import Control.Exception (evaluate)
import Control.Monad (unless, when)
import Data.IORef
import GHC.Stats (getRTSStats, getRTSStatsEnabled, max_live_bytes)
import System.Exit (exitFailure)
import Text.Parsec
import Text.Parsec.String (Parser)
import Text.Parsec.Trace

-- | Characters of input per case.
size :: Int
size = 2000000

-- | The peak live heap allowed, in bytes.
bound :: Integer
bound = 8 * 1024 * 1024

-- | 'size' characters, made as they are read; NOINLINE, with
-- -fno-full-laziness, so that no case shares one input with another.
input :: Int -> String
input n = replicate n 'a'
{-# NOINLINE input #-}

-- | Each combinator twice: inside the loop, run once per character, and
-- around the whole parse, where the state it started from must not be kept.
cases :: [(String, Parser ())]
cases =
  [ ("<|> in a loop", skipMany (char 'b' <|> char 'a') <* eof)
  , ("try in a loop", skipMany (try (string "ab") <|> string "a") <* eof)
  , ("label in a loop", skipMany (char 'a' <?> "x") <* eof)
  , ("<|> around", (whole <|> return ()) <* eof)
  , ("try around", try whole)
  , ("label around", whole <?> "file")
  ]
  where
    whole = skipMany1 (char 'a') >> eof

main :: IO ()
main = do
  enabled <- getRTSStatsEnabled
  unless enabled $ putStrLn "FAIL run with +RTS -T" >> exitFailure
  failed <- newIORef False
  let run name go = do
        ok <- go >>= evaluate  -- the parse runs here, before the peak is read
        peak <- toInteger . max_live_bytes <$> getRTSStats
        let verdict | not ok = "FAIL (the parse failed)"
                    | peak > bound = "FAIL (over " ++ show bound ++ ")"
                    | otherwise = "ok"
        putStrLn (name ++ ": peak live " ++ show peak ++ " bytes: " ++ verdict)
        when (verdict /= "ok") $ writeIORef failed True
  mapM_ (\(name, p) -> run name (return (parsed (runParser p () "" (input size))))) cases
  mapM_ (\(name, p) -> run (name ++ ", traced")
           (return (parsed (fst (runParserTraced defaultTraceOptions p () "" (input size))))))
        cases
  bad <- readIORef failed
  when bad exitFailure
  where
    parsed = either (const False) (const True)
