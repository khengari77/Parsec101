-- Copyright for the MicroHs modules used here: Lennart Augustsson (Apache-2.0).
--
-- Phase 0 custom entry point for the web build (issue #4, way 3).
-- Replaces the REPL: keeps the compilation cache (embedded base, parsec, ...)
-- in memory, and for each request recompiles only the changed user modules,
-- then runs Harness.main in-process, as `mhs -r` does.
--
-- Protocol (stdin is fed by JavaScript through set_input_char):
--   JS writes UserParser.hs, Harness.hs and ex/* into MEMFS, then types "r\n".
--   The driver prints @@COMPILE-ERROR@@ and the error, or the harness output,
--   then @@TIMES@@ <compile ms> <run ms> and @@DONE@@.
module P101Driver (main) where

import qualified Prelude(); import MHSPrelude
import Control.Exception
import System.IO
import System.IO.TimeMilli
import MicroHs.Compile
import MicroHs.Exp (Exp(Var))
import MicroHs.Flags
import MicroHs.Ident (mkIdent, qualIdent)
import MicroHs.Translate (translateAndRun)

foreign import ccall unsafe "GETRAW" c_getRaw :: IO Int

-- Nothing means end of input.
readRequest :: IO (Maybe String)
readRequest = go []
  where
    go acc = do
      i <- c_getRaw
      if i < 0 then return Nothing
      else if i == 10 then return (Just (reverse acc))
      else go (toEnum i : acc)

main :: IO ()
main = do
  let flags = defaultFlags { srcPaths = ["."] }
  cash0 <- loadEmbedded flags emptyCache
  putStrLn "@@READY@@"
  hFlush stdout
  loop flags cash0

loop :: Flags -> Cache -> IO ()
loop flags cash = do
  req <- readRequest
  case req of
    Nothing -> return ()
    Just _  -> runOnce flags cash

runOnce :: Flags -> Cache -> IO ()
runOnce flags cash = do
  t0 <- getTimeMilli
  cash1 <- validateCache flags cash
  r <- try (compileCacheTop flags (mkIdent "Harness") cash1)
  case r of
    Left e -> do
      putStrLn "@@COMPILE-ERROR@@"
      putStrLn (displayException (e :: SomeException))
      t1 <- getTimeMilli
      finish (t1 - t0) 0
      loop flags cash1
    Right ((rmn, ds), _, cash2) -> do
      t1 <- getTimeMilli
      rr <- try (translateAndRun (ds, Var (qualIdent rmn (mkIdent "main"))))
      case rr of
        Left e -> putStrLn ("@@RUN-ERROR@@" ++ displayException (e :: SomeException))
        Right () -> return ()
      t2 <- getTimeMilli
      finish (t1 - t0) (t2 - t1)
      loop flags cash2

finish :: Word -> Word -> IO ()
finish c r = do
  putStrLn ("@@TIMES@@ " ++ show c ++ " " ++ show r)
  putStrLn "@@DONE@@"
  hFlush stdout
