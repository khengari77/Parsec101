module Harness (main) where

-- Phase 0 harness: runs the user's `parser` on every example in ex/
-- and prints one JSON line between markers. The real trace contract
-- (docs/build-plan.md) replaces this in Phase 1.

import Text.Parsec (parse)
import UserParser (parser)

main :: IO ()
main = do
  n <- readFile "ex/n"
  let count = read n :: Int
  results <- mapM runOne [0 .. count - 1]
  putStrLn ("@@BEGIN@@{\"version\":0,\"phase\":\"run\",\"examples\":["
            ++ joinWith "," results ++ "]}@@END@@")

runOne :: Int -> IO String
runOne i = do
  input <- readFile ("ex/" ++ show i)
  let len = length input
  len `seq` return (case parse parser "" input of
    Left err -> obj [("status", jstr "fail"), ("error", jstr (show err))]
    Right v  -> obj [("status", jstr "ok"), ("value", jstr (cut 200 (show v)))])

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
