-- QuickCheck differential tests for the Phase 0 runtime.
--
-- For random batches of inputs (valid ones from Gen.genValid, and mutations
-- of them), the browser build of MicroHs (driven through web/oracle.cjs, the
-- same wasm and runtime code the Web Worker uses) must print exactly the JSON
-- (the trace, version 1) that the same Harness and grammar print when
-- compiled with GHC.
--
-- Each case also edits the user module (a random trailing comment, so the
-- runtime recompiles it), keeps it unchanged (so the runtime skips the
-- re-import, the path test-string edits take), or breaks it first, to check
-- that the runtime reports the error (a compile error, or the guard's refusal
-- of an unknown import) and then recovers. One case in
-- five first starts a run and cancels it after a random delay (Ctrl-C, as
-- the Phase 2 runtime does when a newer edit supersedes a run), so the
-- answer that follows also checks that a cancel leaves the runtime correct.
-- Values are compared whole: the oracle turns off the harness's
-- 200-character cut.
--
-- Built once per grammar: ghc -i<grammar> -ihs -itest/gen/<grammar> test/Differential.hs
-- Usage: differential BUILD_DIR GRAMMAR_DIR CASES
module Main (main) where

import Control.Exception (IOException, try)
import Control.Monad (unless)
import Data.IORef
import Data.Maybe (fromMaybe, isJust)
import System.Environment (getArgs, lookupEnv)
import System.Exit
import System.IO
import System.Process
import Test.QuickCheck
import Test.QuickCheck.Monadic
import Test.QuickCheck.Random (mkQCGen)
import Text.Read (readMaybe)

import Gen (genValid, alphabet)
import Text.Parsec (parse)
import Text.Parsec.Trace.Run (RunOptions (..), defaultRunOptions, jstr, renderRun)
import UserParser (parser)

-- A Break is the text that breaks the module and the phase it must give: the
-- guard refuses an unknown import before it reaches the compiler.
data Edit = Comment String | Same | Break String String
  deriving Show

-- The edit, an optional cancelled run first (cancelled after this many
-- milliseconds), and the inputs.
data Case = Case Edit (Maybe Int) [String]
  deriving Show

-- A mutation of a valid input: insert, delete or replace characters, or cut it.
mutate :: String -> Gen String
mutate s = do
  k <- choose (1, 3)
  go k s
  where
    go 0 t = return t
    go k t = do
      t' <- oneof
        [ do i <- choose (0, length t); c <- elements alphabet; return (take i t ++ [c] ++ drop i t)
        , if null t then return t else do i <- choose (0, length t - 1); return (take i t ++ drop (i + 1) t)
        , if null t then return t else do i <- choose (0, length t - 1); c <- elements alphabet; return (take i t ++ [c] ++ drop (i + 1) t)
        , do i <- choose (0, length t); return (take i t) ]
      go (k - 1 :: Int) t'

genInput :: Gen String
genInput = frequency [(3, genValid), (3, genValid >>= mutate), (1, listOf (elements alphabet))]

genEdit :: Gen Edit
genEdit = frequency
  [ (7, Comment <$> listOf (elements (['a' .. 'z'] ++ " \x0628")))
  , (2, return Same)
  , (1, uncurry Break <$> elements [ ("\nbroken = (\n", "compile"), ("\nimport Nowhere.At.All\n", "rejected")
                                    , ("\nx :: Int\nx = \"not an int\"\n", "compile") ]) ]

instance Arbitrary Case where
  arbitrary = Case <$> genEdit
                   <*> frequency [(4, return Nothing), (1, Just <$> choose (0, 1500))]
                   <*> (choose (1, 5) >>= \n -> vectorOf n genInput)
  shrink (Case e cancel xs) =
    [ Case e' cancel xs | e' <- shrinkEdit e ] ++
    [ Case e Nothing xs | isJust cancel ] ++
    [ Case e cancel ys | ys <- shrinkList shrinkInput xs, not (null ys) ]
    where
      shrinkEdit (Break _ _) = [Comment ""]
      shrinkEdit (Comment c) | not (null c) = [Comment ""]
      shrinkEdit _ = []
      shrinkInput s = [ take i s ++ drop (i + 1) s | i <- [0 .. length s - 1] ] ++ [take (length s `div` 2) s | length s > 1]

-- The oracle process. If the browser build crashes (the Node process dies),
-- the case fails with phase "crash" and the next request starts a new oracle,
-- so shrinking keeps working.
data Oracle = Oracle String String (IORef (Maybe (Handle, Handle, ProcessHandle)))

newOracle :: String -> String -> IO Oracle
newOracle build gdir = Oracle build gdir <$> newIORef Nothing

start :: Oracle -> IO (Handle, Handle, ProcessHandle)
start (Oracle build gdir ref) = do
  cur <- readIORef ref
  case cur of
    Just hs -> return hs
    Nothing -> do
      (Just hin, Just hout, _, ph) <- createProcess
        (proc "node" ["web/oracle.cjs", build, gdir]) { std_in = CreatePipe, std_out = CreatePipe }
      mapM_ (`hSetEncoding` utf8) [hin, hout]
      hSetBuffering hin LineBuffering
      ready <- hGetLine hout
      unless (ready == "ready") $ die ("oracle: " ++ ready)
      writeIORef ref (Just (hin, hout, ph))
      return (hin, hout, ph)

stopOracle :: Oracle -> IO ()
stopOracle (Oracle _ _ ref) = do
  cur <- readIORef ref
  case cur of
    Just (hin, _, ph) -> do
      _ <- try (hClose hin) :: IO (Either IOException ())
      _ <- waitForProcess ph
      writeIORef ref Nothing
    Nothing -> return ()

ask :: Oracle -> String -> [String] -> IO (String, String)
ask oracle = askCancel oracle Nothing

-- With Just ms, the oracle cancels the run after ms milliseconds.
askCancel :: Oracle -> Maybe Int -> String -> [String] -> IO (String, String)
askCancel oracle cancel suffix inputs = do
  (hin, hout, _) <- start oracle
  r <- try (do
    hPutStrLn hin ("{\"suffix\":" ++ jstr suffix ++ ",\"inputs\":[" ++ commaSep (map jstr inputs) ++ "]"
                   ++ maybe "" (\ms -> ",\"cancelAfterMs\":" ++ show ms) cancel ++ "}")
    hFlush hin
    phase <- hGetLine hout
    json <- hGetLine hout
    return (phase, json))
  case r of
    Right x -> return x
    Left e -> do
      stopOracle oracle
      return ("crash", show (e :: IOException))
  where commaSep [] = ""
        commaSep xs = foldr1 (\a b -> a ++ "," ++ b) xs

-- The suffix of the last module that compiled, for the Same edit.
prop_sameAsGhc :: Oracle -> IORef Int -> IORef (Maybe String) -> Case -> Property
prop_sameAsGhc oracle counter lastGood (Case edit cancel inputs) = monadicIO $ do
  n <- run (atomicModifyIORef' counter (\k -> (k + 1, k)))
  -- A run cancelled partway: whatever it answers, the runtime must stay correct.
  case cancel of
    Just ms -> do
      (phase, _) <- run (askCancel oracle (Just ms) ("\n-- cancelled " ++ show n ++ "\n") inputs)
      monitor (counterexample ("the cancelled run gave phase " ++ phase))
      assert (phase `elem` ["cancelled", "run"])
    Nothing -> return ()
  -- A broken module must give its error (a compile error, or the guard's
  -- refusal), and the next request must recover.
  case edit of
    Break b want -> do
      (phase, _) <- run (ask oracle b inputs)
      monitor (counterexample ("broken module gave phase " ++ phase ++ ", not " ++ want))
      assert (phase == want)
    _ -> return ()
  prev <- run (readIORef lastGood)
  let suffix = case edit of
        Comment c -> "\n-- edit " ++ show n ++ " " ++ c ++ "\n"
        Same -> fromMaybe "\n-- same\n" prev
        Break _ _ -> "\n-- recovered " ++ show n ++ "\n"
  (phase, json) <- run (ask oracle suffix inputs)
  run (writeIORef lastGood (if phase == "run" then Just suffix else Nothing))
  let expected = renderRun defaultRunOptions { runLimit = Nothing } parser inputs
      oks = map parses inputs
  monitor (counterexample ("phase: " ++ phase ++ "\nbrowser build: " ++ json ++ "\nGHC:           " ++ expected))
  monitor (classify (any (elem '\x0628') inputs || any (elem '\x1F600') inputs) "non-ASCII input")
  monitor (classify (case edit of Break _ _ -> True; _ -> False) "broken module first")
  monitor (classify (isJust cancel) "cancelled run first")
  -- A Same edit with no module that compiled before sends a new suffix, so
  -- it recompiles: count it only when the module really is unchanged.
  monitor (classify (case edit of Same -> isJust prev; _ -> False) "module unchanged (no re-import)")
  monitor (tabulate "inputs" [ if ok then "parse ok" else "parse fails" | ok <- oks ])
  assert (phase == "run" && json == expected)

-- Does GHC's build of the grammar parse this input?
parses :: String -> Bool
parses i = either (const False) (const True) (parse parser "" i)

-- The generator's coverage, checked on its own with checkCoverage (main):
-- at least 20% of the cases must have an input that parses, so a generator
-- that drifted to only failures can't pass. GHC alone decides it, so this
-- needs no browser build and costs next to nothing.
prop_coverage :: Case -> Property
prop_coverage (Case _ _ inputs) = cover 20 (any parses inputs) "some input parses" True

main :: IO ()
main = do
  [build, gdir, cases] <- getArgs
  hSetEncoding stdout utf8
  -- CI sets P101_QC_SEED (a fixed seed, so a re-run gives the same result)
  -- and P101_QC_SCALE (a multiplier on CASES for the weekly run). Without a
  -- seed one is drawn at random, and it is printed either way, so any
  -- failure can be replayed with P101_QC_SEED=<seed>.
  -- The property runs exactly CASES * P101_QC_SCALE cases. Its coverage is
  -- a separate run first: checkCoverage doesn't stop at maxSuccess (it runs
  -- until QuickCheck is statistically sure), so it can't share a run with
  -- the count. It starts at 100 cases, whatever CASES is.
  given <- (>>= readMaybe) <$> lookupEnv "P101_QC_SEED"
  qcSeed <- maybe (generate (choose (0, maxBound :: Int))) return given
  qcScale <- maybe 1 (max 1) . (>>= readMaybe) <$> lookupEnv "P101_QC_SCALE"
  putStrLn ("P101_QC_SEED=" ++ show qcSeed)
  let n = read cases * qcScale
      args = stdArgs { maxSuccess = n, maxShrinks = 50, replay = Just (mkQCGen qcSeed, 0) }
      failWith msg = do
        putStrLn msg
        putStrLn ("Replay with: P101_QC_SEED=" ++ show qcSeed ++ " (and the same CASES and P101_QC_SCALE)")
        exitFailure
  putStrLn "Coverage of the generator (GHC only):"
  c <- quickCheckWithResult args { maxSuccess = 100 } (checkCoverage prop_coverage)
  unless (isSuccess c) $ failWith "FAIL: the generator's coverage"
  putStrLn ("The browser build against GHC, " ++ show n ++ " cases:")
  oracle <- newOracle build gdir
  counter <- newIORef 0
  lastGood <- newIORef Nothing
  r <- quickCheckWithResult args (prop_sameAsGhc oracle counter lastGood)
  stopOracle oracle
  unless (isSuccess r) $ failWith "FAIL: the browser build differs from GHC"
  -- Without checkCoverage a passing run is exactly maxSuccess cases; this
  -- keeps it so.
  putStrLn ("ran " ++ show (numTests r) ++ " cases, asked for " ++ show n)
  unless (numTests r == n) $ failWith "FAIL: the number of cases run is not the number asked for"
