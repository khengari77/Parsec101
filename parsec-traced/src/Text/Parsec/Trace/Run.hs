-----------------------------------------------------------------------------
-- |
-- Module      :  Text.Parsec.Trace.Run
-- License     :  BSD-style (see the LICENSE file)
--
-- Parsec101 (parsec-traced): run a parser on a batch of examples and print
-- the trace, as the JSON document of version 1 of the trace contract
-- (docs/build-plan.md, "Trace contract"). The playground's harness is
--
-- > main = runExamples parser
--
-- The JSON is written by hand, so the fork needs no JSON library: it must
-- build under MicroHs too.
-----------------------------------------------------------------------------

module Text.Parsec.Trace.Run
    ( -- * The harness
      runExamples
      -- * Rendering
    , RunOptions(..)
    , defaultRunOptions
    , renderRun
    , renderExample
    , jstr
    ) where

import Control.Exception ( SomeException, evaluate, try )
import Data.List ( intercalate, nub )
import System.IO

import Text.Parsec.Error
import Text.Parsec.Pos ( sourceColumn, sourceLine )
import Text.Parsec.Prim ( Parsec )
import Text.Parsec.Trace

data RunOptions = RunOptions
    { runLimit :: Maybe Int
      -- ^ How many characters of each value's 'show' to keep ("..." marks
      -- a cut); 'Nothing' keeps all of it.
    , runTrace :: TraceOptions
    }

-- | Values cut to 200 characters, and 'defaultTraceOptions'.
defaultRunOptions :: RunOptions
defaultRunOptions = RunOptions { runLimit = Just 200, runTrace = defaultTraceOptions }

-- | Runs the parser on every example in the directory @ex/@ and prints the
-- JSON document on one line, between markers:
-- @\@\@BEGIN\<nonce>\@\@{...}\@\@END\<nonce>\@\@@.
--
-- @ex/@ holds @n@, the number of examples, and the examples @0@ to @n-1@;
-- optionally @limit@ (characters of each value kept, 200 by default, 0
-- keeps all), @cap@ (the trace's cap, 'traceCap' by default), @tokens@ (1
-- for token events) and @nonce@ (a word the caller picks for each run, so
-- that text the parser prints itself can't pass for the result; empty by
-- default). Files are read, and the output written, as UTF-8.
runExamples :: Show a => Parsec String () a -> IO ()
runExamples p = do
    hSetEncoding stdout utf8
    n <- required "n"
    inputs <- mapM (required . show) [0 .. read n - 1 :: Int]
    limit <- setting "limit" 200
    cap <- setting "cap" (traceCap defaultTraceOptions)
    tokens <- setting "tokens" (0 :: Int)
    nonce <- maybe "" (filter (/= '\n')) <$> readEx "nonce"
    let o = RunOptions
              { runLimit = if limit <= 0 then Nothing else Just limit
              , runTrace = defaultTraceOptions { traceCap = cap, traceTokens = tokens /= 0 } }
    putStrLn ("@@BEGIN" ++ nonce ++ "@@" ++ renderRun o p inputs ++ "@@END" ++ nonce ++ "@@")
    hFlush stdout
  where
    required name = readEx name >>= maybe (ioError (userError ("ex/" ++ name ++ " is missing"))) return
    setting name def = maybe def read <$> readEx name

-- | The file @ex/\<name>@, read whole as UTF-8, or 'Nothing' if it can't
-- be read.
readEx :: String -> IO (Maybe String)
readEx name = do
    r <- try $ do
        h <- openFile ("ex/" ++ name) ReadMode
        hSetEncoding h utf8
        s <- hGetContents h
        _ <- evaluate (length s)
        hClose h
        return s
    return (either (\e -> const Nothing (e :: SomeException)) Just r)

-- | The JSON document for a batch of examples.
renderRun :: Show a => RunOptions -> Parsec String () a -> [String] -> String
renderRun o p inputs =
    "{\"version\":1,\"phase\":\"run\",\"examples\":["
    ++ intercalate "," (map (renderExample o p) inputs) ++ "]}"

-- | The JSON object for one example.
renderExample :: Show a => RunOptions -> Parsec String () a -> String -> String
renderExample o p input = obj
    [ ("input", jstr input)
    , ("status", jstr (either (const "fail") (const "ok") res))
    , ("value", either (const "null") (jstr . maybe id cut (runLimit o) . show) res)
    , ("consumed", show (traceConsumed tr))
    , ("spans", arr (map spanJ (spanTree (traceSpans tr))))
    , ("attempts", arr (map eventJ (traceEvents tr)))
    , ("error", either errorJ (const "null") res)
    , ("truncated", if traceTruncated tr then "true" else "false")
    ]
  where
    (res, tr) = runParserTraced (runTrace o) p () "" input

cut :: Int -> String -> String
cut n s = case splitAt n s of
    (a, []) -> a
    (a, _)  -> a ++ "..."

------------------------------------------------------------------------------
-- Spans as a tree

data Tree = Node Span [Tree]

-- | The spans, which come in the order they finished (children first), as
-- a forest in input order. A span whose parent was dropped by the cap
-- stays at the top.
spanTree :: [Span] -> [Tree]
spanTree = go []
  where
    -- pending: trees not yet claimed by a parent, newest first
    go pending [] = reverse pending
    go pending (s : rest) =
        let (kids, others) = span (\(Node k _) -> spanDepth k > spanDepth s) pending
        in go (Node s (reverse kids) : others) rest

spanJ :: Tree -> String
spanJ (Node s kids) = obj
    [ ("name", jstr (spanName s))
    , ("start", show (spanStart s))
    , ("end", show (spanEnd s))
    , ("children", arr (map spanJ kids))
    ]

------------------------------------------------------------------------------
-- Events and errors

-- | An event; @end@ only for the kinds that end (ok and the two failures),
-- and @token@ only on token events.
eventJ :: Event -> String
eventJ e = obj $
    [ ("ev", jstr name), ("label", jstr (evLabel e)), ("at", show (evAt e)) ]
    ++ [ ("end", show (evEnd e)) | ends ]
    ++ [ ("depth", show (evDepth e)) ]
    ++ [ ("token", "true") | evToken e ]
  where
    (name, ends) = case evKind e of
        EvEnter        -> ("enter", False)
        EvOk           -> ("ok", True)
        EvFailEmpty    -> ("fail-empty", True)
        EvFailConsumed -> ("fail-consumed", True)
        EvRewind       -> ("rewind", False)
        EvCommit       -> ("commit", False)

-- | An error. @unexpected@, @expected@ and @messages@ are what parsec's
-- own rendering (@rendered@) shows, in its order: empty and repeated
-- entries dropped, and a system "unexpected" only when there is no other.
errorJ :: ParseError -> String
errorJ err = obj
    [ ("offset", show (errorOffset err))
    , ("line", show (sourceLine pos))
    , ("column", show (sourceColumn pos))
    , ("unexpected", arr (map jstr unexpected))
    , ("expected", arr (map jstr (clean [ m | Expect m <- msgs ])))
    , ("messages", arr (map jstr (clean [ m | Message m <- msgs ])))
    , ("rendered", jstr (show err))
    ]
  where
    pos = errorPos err
    msgs = errorMessages err
    clean = nub . filter (not . null)
    unexpected = case ([ m | UnExpect m <- msgs ], [ m | SysUnExpect m <- msgs ]) of
        ([], m : _) -> [if null m then "end of input" else m]
        (us, _)     -> clean us

------------------------------------------------------------------------------
-- JSON

obj :: [(String, String)] -> String
obj kvs = "{" ++ intercalate "," [ jstr k ++ ":" ++ v | (k, v) <- kvs ] ++ "}"

arr :: [String] -> String
arr xs = "[" ++ intercalate "," xs ++ "]"

-- | A JSON string. Other code points are written as they are (the output
-- is UTF-8), except control characters, surrogates (which UTF-8 can't
-- carry) and \'\@\', which is escaped so that no string can contain the
-- markers around the document.
jstr :: String -> String
jstr s = "\"" ++ concatMap esc s ++ "\""
  where
    esc '"'  = "\\\""
    esc '\\' = "\\\\"
    esc '\n' = "\\n"
    esc '\r' = "\\r"
    esc '\t' = "\\t"
    esc '@'  = "\\u0040"
    esc c | c < ' ' || (c >= '\xD800' && c <= '\xDFFF') = "\\u" ++ pad4 (hex (fromEnum c))
          | otherwise = [c]
    pad4 h = replicate (4 - length h) '0' ++ h
    hex 0 = "0"
    hex k = go k ""
      where go 0 acc = acc
            go m acc = go (m `div` 16) ("0123456789abcdef" !! (m `mod` 16) : acc)
