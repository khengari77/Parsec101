module Harness (main) where

-- A harness for real.cjs's --serve-faults and --serve-mask, which no code
-- that passes the guard could be: it throws what the playground's harness
-- never lets out, and it times the cancel's interrupt to the reduction.
-- The first test string says what it does:
--  - "async": prints @@ARM@@ (on which the test sends a cancel's Ctrl-C),
--    then throws an async exception that isn't the interrupt, before the
--    interrupt can land (MicroHs takes it at its next time slice, up to
--    100,000 reductions later);
--  - "bad-message": the same, with an exception whose message throws;
--  - "landing": starts a time slice (yield), prints @@ARM@@, and counts
--    reductions until the interrupt lands; then prints @@LANDED n@@, n the
--    reductions from the start of the slice to the last count before it,
--    and writes "0" to ex/cancel, so the serve loop's wait ends;
--  - "at async n" / "at bad-message n": the same count, to n, then throws
--    as "async" or "bad-message" does. For n below landing's it throws
--    while the interrupt is pending or before it is found, as the count is
--    the same loop. It can't say so: printing takes a pending interrupt;
--  - anything else: a result, after about 300,000 reductions of work, so
--    that an interrupt still pending from an earlier run would land in it.
--
-- The counts are MicroHs's (System.RTS.getStats). A time slice is a fixed
-- number of reductions (SLICE), and yield starts a new one when no other
-- thread runs. MicroHs finds the Ctrl-C when a slice ends; the interrupt is
-- then pending until the main thread takes it, at its next slice end or
-- when anything unmasks. So the same request finds it, and lands it, at
-- about the same reduction every time.

import Control.Concurrent (yield)
import Control.Exception
import Control.Monad (unless)
import Data.IORef
import Data.Typeable (Typeable)
import System.IO
import System.RTS (getStats, reductions)

data Bad = Bad deriving (Typeable)

instance Show Bad where
  show _ = error "a message that throws"

instance Exception Bad

main :: IO ()
main = do
  nonce <- readFile "ex/nonce"
  how <- readFile "ex/0"
  length nonce `seq` length how `seq` return ()
  case words how of
    ["async"] -> arm >> throwIO ThreadKilled
    ["bad-message"] -> arm >> throwIO Bad
    ["landing"] -> landing
    ["at", "async", n] -> at (read n) >> throwIO ThreadKilled
    ["at", "bad-message", n] -> at (read n) >> throwIO Bad
    _ -> sum [1 .. 100000 :: Int] `seq`
      putStrLn ("@@BEGIN" ++ nonce ++ "@@{\"version\":1,\"examples\":[]}@@END" ++ nonce ++ "@@")

arm :: IO ()
arm = putStrLn "@@ARM@@" >> hFlush stdout

-- The reductions so far.
now :: IO Int
now = fmap (fromIntegral . reductions) getStats

-- A new time slice starts here: the reductions at its start.
slice :: IO Int
slice = yield >> now

-- Counts the reductions from s0 into ref until there are n.
count :: IORef Int -> Int -> Int -> IO ()
count ref s0 n = go
  where
    go = do
      s <- now
      writeIORef ref (s - s0)
      unless (s - s0 >= n) go

landing :: IO ()
landing = do
  ref <- newIORef 0
  s0 <- slice
  arm
  r <- try (count ref s0 maxBound)
  writeFile "ex/cancel" "0"
  n <- readIORef ref
  case r of
    Left e -> putStrLn ("@@LANDED " ++ show n ++ " " ++ show (e :: SomeException) ++ "@@")
    Right () -> return ()
  hFlush stdout

at :: Int -> IO ()
at n = do
  ref <- newIORef 0
  s0 <- slice
  arm
  count ref s0 n
