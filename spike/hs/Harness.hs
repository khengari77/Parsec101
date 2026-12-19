module Harness (main, render, renderWith, jstr) where

-- Phase 0 harness: runs the user's `parser` on every example in ex/
-- and prints one JSON line between markers. The real trace contract
-- (docs/build-plan.md) replaces this in Phase 1.

import System.Directory (doesFileExist)
import Text.Parsec (parse)
import UserParser (parser)

main :: IO ()
main = do
  n <- readFile "ex/n"
  let count = read n :: Int
  inputs <- mapM readInput [0 .. count - 1]
  -- ex/limit, if present, is how many characters of each value to keep
  -- (0 keeps all of it). The UI default is 200; the QuickCheck oracle uses 0.
  hasLimit <- doesFileExist "ex/limit"
  limit <- if hasLimit then fmap read (readFile "ex/limit") else return 200
  let lim = if limit <= 0 then Nothing else Just (limit :: Int)
  -- ex/nonce, if present, is a random word the session writes for every
  -- run and puts inside both markers, so text the parser prints itself
  -- (Debug.Trace) can't pass for the result. Without it the markers are
  -- @@BEGIN@@ and @@END@@ (the native smoke test).
  hasNonce <- doesFileExist "ex/nonce"
  nonce <- if hasNonce then fmap (filter (/= '\n')) (readFile "ex/nonce") else return ""
  length nonce `seq` putStrLn ("@@BEGIN" ++ nonce ++ "@@" ++ renderWith lim inputs ++ "@@END" ++ nonce ++ "@@")

readInput :: Int -> IO String
readInput i = do
  input <- readFile ("ex/" ++ show i)
  length input `seq` return input

-- The JSON for a batch of inputs, each value's show cut to 200 characters.
render :: [String] -> String
render = renderWith (Just 200)

-- The JSON for a batch of inputs, each value's show cut to the given number
-- of characters, or whole with Nothing. The QuickCheck tests call this under
-- GHC with Nothing and compare it with what the browser build prints.
renderWith :: Maybe Int -> [String] -> String
renderWith lim inputs =
  "{\"version\":0,\"phase\":\"run\",\"examples\":[" ++ joinWith "," (map (runOne lim) inputs) ++ "]}"

runOne :: Maybe Int -> String -> String
runOne lim input = case parse parser "" input of
  Left err -> obj [("status", jstr "fail"), ("error", jstr (show err))]
  Right v  -> obj [("status", jstr "ok"), ("value", jstr (maybe id cut lim (show v)))]

cut :: Int -> String -> String
cut n s = case splitAt n s of
  (a, []) -> a
  (a, _)  -> a ++ "..."

obj :: [(String, String)] -> String
obj kvs = "{" ++ joinWith "," [ jstr k ++ ":" ++ v | (k, v) <- kvs ] ++ "}"

jstr :: String -> String
jstr s = "\"" ++ concatMap esc s ++ "\""
  where
    esc '"'  = "\\\""
    esc '\\' = "\\\\"
    esc '\n' = "\\n"
    esc '\r' = "\\r"
    esc '\t' = "\\t"
    -- '@' is escaped so no string can contain the @@BEGIN@@/@@END@@ markers.
    esc '@'  = "\\u0040"
    esc c | c < ' '   = "\\u" ++ pad4 (hex (fromEnum c))
          | otherwise = [c]
    pad4 h = replicate (4 - length h) '0' ++ h
    hex 0 = "0"
    hex k = go k ""
      where go 0 acc = acc
            go m acc = go (m `div` 16) ("0123456789abcdef" !! (m `mod` 16) : acc)

joinWith :: String -> [String] -> String
joinWith _ [] = ""
joinWith sep (x:xs) = x ++ concatMap (sep ++) xs
