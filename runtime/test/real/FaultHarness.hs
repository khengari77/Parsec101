module Harness (main) where

-- A harness for real.cjs's --serve-faults, which no code that passes the
-- guard could be: it throws what the playground's harness never lets out.
-- The first test string says what it does:
--  - "async": prints @@ARM@@ (on which the test sends a cancel's Ctrl-C),
--    then throws an async exception that isn't the interrupt, before the
--    interrupt can land (MicroHs takes it at its next time slice, up to
--    100,000 reductions later);
--  - "bad-message": the same, with an exception whose message throws;
--  - anything else: a result, after about 300,000 reductions of work, so
--    that an interrupt still pending from an earlier run would land in it.

import Control.Exception
import Data.Typeable (Typeable)
import System.IO

data Bad = Bad deriving (Typeable)

instance Show Bad where
  show _ = error "a message that throws"

instance Exception Bad

main :: IO ()
main = do
  nonce <- readFile "ex/nonce"
  how <- readFile "ex/0"
  length nonce `seq` length how `seq` return ()
  case how of
    "async" -> arm >> throwIO ThreadKilled
    "bad-message" -> arm >> throwIO Bad
    _ -> sum [1 .. 100000 :: Int] `seq`
      putStrLn ("@@BEGIN" ++ nonce ++ "@@{\"version\":1,\"examples\":[]}@@END" ++ nonce ++ "@@")
  where
    arm = putStrLn "@@ARM@@" >> hFlush stdout
