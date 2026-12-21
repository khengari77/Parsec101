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

import Control.Exception ( evaluate, try )
import Data.Char ( isSpace )
import Data.List ( nub )
import System.IO
import System.IO.Error ( isDoesNotExistError )
import Text.Read ( readMaybe )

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
-- @\@\@BEGIN\<nonce>\@\@{...}\@\@END\<nonce>\@\@@. The parser reads a
-- 'String' and has no user state (@'Parsec' String () a@).
--
-- @ex/@ holds @n@, the number of examples, and the examples @0@ to @n-1@;
-- optionally @limit@ (characters of each value kept, 200 by default, 0
-- keeps all), @cap@ (the trace's cap, 'traceCap' by default), @tokens@ (1
-- for token events, 0 for none, the default) and @nonce@ (a word the
-- caller picks for each run, so that text the parser prints itself can't
-- pass for the result; empty by default). An empty @limit@, @cap@ or
-- @tokens@ is the same as none, so a caller that keeps old files around
-- can ask for the default without knowing it. Files are read, and the
-- output written, as UTF-8.
--
-- Every file is read, and every number checked, before anything is
-- printed: a missing or malformed one is an 'IOError' naming it. The
-- document itself is written as it is rendered, so if the parser throws
-- (@error@, @undefined@, a @many@ of a parser that accepts nothing), the
-- line stops where it was and has no END marker. A caller takes only a
-- line with both markers as a result.
runExamples :: Show a => Parsec String () a -> IO ()
runExamples p = do
    hSetEncoding stdout utf8
    n <- number "n" Nothing
    inputs <- mapM (required . show) [0 .. n - 1]
    limit <- number "limit" (Just 200)
    cap <- number "cap" (Just (traceCap defaultTraceOptions))
    tokens <- number "tokens" (Just 0)
    nonce <- maybe "" (filter (not . isSpace)) <$> readEx "nonce"
    let o = RunOptions
              { runLimit = if limit <= 0 then Nothing else Just limit
              , runTrace = defaultTraceOptions { traceCap = cap, traceTokens = tokens /= 0 } }
    putStrLn ("@@BEGIN" ++ nonce ++ "@@" ++ renderRun o p inputs ++ "@@END" ++ nonce ++ "@@")
    hFlush stdout
  where
    required name = readEx name >>= maybe (missing name) return
    number :: String -> Maybe Int -> IO Int
    number name def = do
        m <- readEx name
        case m of
            Nothing -> maybe (missing name) return def
            Just s | Just d <- def, all isSpace s -> return d
            Just s -> case readMaybe (trim s) of
                Just k -> return k
                Nothing -> ioError (userError ("ex/" ++ name ++ ": not a whole number: " ++ show s))
    missing name = ioError (userError ("ex/" ++ name ++ " is missing"))
    trim = reverse . dropWhile isSpace . reverse . dropWhile isSpace

-- | The file @ex/\<name>@, read whole as UTF-8, or 'Nothing' if there is
-- no such file. Any other failure (unreadable, not UTF-8) is an 'IOError'
-- naming the file.
readEx :: String -> IO (Maybe String)
readEx name = do
    r <- try $ do
        h <- openFile path ReadMode
        hSetEncoding h utf8
        s <- hGetContents h
        _ <- evaluate (length s)
        hClose h
        return s
    case r of
        Right s -> return (Just s)
        Left e
            | isDoesNotExistError e -> return Nothing
            | otherwise -> ioError (userError (path ++ ": " ++ show e))
  where
    path = "ex/" ++ name

-- | The JSON document for a batch of examples.
renderRun :: Show a => RunOptions -> Parsec String () a -> [String] -> String
renderRun o p inputs =
    ( str "{\"version\":1,\"phase\":\"run\",\"examples\":"
    . arr (map (renderExampleS o p) inputs)
    . chr '}' ) ""

-- | The JSON object for one example.
renderExample :: Show a => RunOptions -> Parsec String () a -> String -> String
renderExample o p input = renderExampleS o p input ""

renderExampleS :: Show a => RunOptions -> Parsec String () a -> String -> ShowS
renderExampleS o p input = obj
    [ ("input", jstrS input)
    , ("status", str (either (const "\"fail\"") (const "\"ok\"") res))
    , ("value", either (const (str "null")) (jstrS . maybe id cut (runLimit o) . show) res)
    , ("consumed", shows (traceConsumed tr))
    , ("spans", arr (map spanJ (spanRows (spanTree (traceSpans tr)))))
    , ("attempts", arr (map eventJ (traceEvents tr)))
    , ("error", either errorJ (const (str "null")) res)
    , ("truncated", str (if traceTruncated tr then "true" else "false"))
    ]
  where
    (res, tr) = runParserTraced (runTrace o) p () "" input

cut :: Int -> String -> String
cut n s = case splitAt n s of
    (a, []) -> a
    (a, _)  -> a ++ "..."

------------------------------------------------------------------------------
-- Spans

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

-- | The forest as rows in input order, each span before the spans inside
-- it, with its depth in the forest: 0 at the top, one more than its
-- parent's below. The JSON is this flat list and not nested objects, so
-- that a reader never has to recurse as deep as the labels nest.
spanRows :: [Tree] -> [(Int, Span)]
spanRows = foldr (row 0) []
  where
    row d (Node s kids) rest = (d, s) : foldr (row (d + 1)) rest kids

spanJ :: (Int, Span) -> ShowS
spanJ (d, s) = obj
    [ ("name", jstrS (spanName s))
    , ("start", shows (spanStart s))
    , ("end", shows (spanEnd s))
    , ("depth", shows d)
    ]

------------------------------------------------------------------------------
-- Events and errors

-- | An event: @end@ on every kind but @enter@, and @token@ only on token
-- events.
eventJ :: Event -> ShowS
eventJ e = obj $
    [ ("ev", str name), ("label", jstrS (evLabel e)), ("at", shows (evAt e)) ]
    ++ [ ("end", shows (evEnd e)) | evKind e /= EvEnter ]
    ++ [ ("depth", shows (evDepth e)) ]
    ++ [ ("token", str "true") | evToken e ]
  where
    name = case evKind e of
        EvEnter        -> "\"enter\""
        EvOk           -> "\"ok\""
        EvFailEmpty    -> "\"fail-empty\""
        EvFailConsumed -> "\"fail-consumed\""
        EvRewind       -> "\"rewind\""
        EvCommit       -> "\"commit\""

-- | An error. @unexpected@, @expected@ and @messages@ are what parsec's
-- own rendering (@rendered@) shows, in its order: empty and repeated
-- entries dropped, and a system "unexpected" only when there is no other.
errorJ :: ParseError -> ShowS
errorJ err = obj
    [ ("offset", shows (errorOffset err))
    , ("line", shows (sourceLine pos))
    , ("column", shows (sourceColumn pos))
    , ("unexpected", arr (map jstrS unexpected))
    , ("expected", arr (map jstrS (clean [ m | Expect m <- msgs ])))
    , ("messages", arr (map jstrS (clean [ m | Message m <- msgs ])))
    , ("rendered", jstrS (show err))
    ]
  where
    pos = errorPos err
    msgs = errorMessages err
    clean = nub . filter (not . null)
    unexpected = case ([ m | UnExpect m <- msgs ], [ m | SysUnExpect m <- msgs ]) of
        ([], m : _) -> [if null m then "end of input" else m]
        (us, _)     -> clean us

------------------------------------------------------------------------------
-- JSON, as 'ShowS' so the document is built in one pass

str :: String -> ShowS
str = showString

chr :: Char -> ShowS
chr = showChar

obj :: [(String, ShowS)] -> ShowS
obj kvs = chr '{' . commas [ chr '"' . str k . str "\":" . v | (k, v) <- kvs ] . chr '}'

arr :: [ShowS] -> ShowS
arr xs = chr '[' . commas xs . chr ']'

commas :: [ShowS] -> ShowS
commas []       = id
commas (x : xs) = x . foldr (\y acc -> chr ',' . y . acc) id xs

-- | A JSON string. Code points are written as they are (the output is
-- UTF-8), except @"@, @\\@ and control characters below U+0020, which are
-- escaped; \'\@\', escaped so that no string can contain the markers
-- around the document; and surrogates (U+D800 to U+DFFF), which neither
-- UTF-8 nor a JSON decoder accepts alone, written as U+FFFD.
jstr :: String -> String
jstr s = jstrS s ""

jstrS :: String -> ShowS
jstrS s rest = '"' : foldr esc ('"' : rest) s
  where
    esc '"'  r = '\\' : '"' : r
    esc '\\' r = '\\' : '\\' : r
    esc '\n' r = '\\' : 'n' : r
    esc '\r' r = '\\' : 'r' : r
    esc '\t' r = '\\' : 't' : r
    esc '@'  r = "\\u0040" ++ r
    esc c r
        | c < ' ' = '\\' : 'u' : '0' : '0' : hexDigit (fromEnum c `div` 16) : hexDigit (fromEnum c `mod` 16) : r
        | c >= '\xD800' && c <= '\xDFFF' = '\xFFFD' : r
        | otherwise = c : r
    hexDigit k = "0123456789abcdef" !! k
