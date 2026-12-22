{-# LANGUAGE CPP #-}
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
    , runExample
      -- * Rendering
    , RunOptions(..)
    , defaultRunOptions
    , renderRun
    , renderExample
    , jstr
    ) where

import Control.Exception
    ( AsyncException, ErrorCall(..), SomeAsyncException, SomeException(..)
    , displayException, evaluate, finally, fromException, throwIO, try )
import Control.Monad ( when )
import qualified Data.ByteString as B
import Data.Char ( isSpace )
import Data.List ( nub )
import Data.Maybe ( isJust )
import qualified Data.Text as T
import Data.Text.Encoding ( encodeUtf8 )
import Data.Typeable ( cast )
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
-- pass for the result; empty by default). Once it has read @nonce@, and
-- before the parser runs, the harness empties that file, so the parser
-- can't read it either: a caller writes a new one for every run. An empty
-- @limit@, @cap@ or @tokens@ is the same as none, so a caller that keeps
-- old files around can ask for the default without knowing it. Files are
-- read, and the output written, as UTF-8.
--
-- Every file is read, and every number checked, before anything is
-- printed: a missing or malformed one is an 'IOError' naming it.
--
-- An example whose parse or value throws (@error@, @undefined@, a @many@
-- of a parser that accepts nothing) is an example of status @exception@,
-- and the others are as they would be without it ('runExample'). Only an
-- asynchronous exception, such as the interrupt that cancels a run, stops
-- the document: the line then ends where it was, with no END marker. A
-- caller takes only a line with both markers as a result. A stack overflow
-- isn't an exception in MicroHs: it ends the program, so the worker
-- reports a crash.
--
-- The document is written as bytes, each example encoded whole before it
-- is written: under MicroHs a 'putStr' costs a C call for each character,
-- which in the web build was most of the time a run took.
runExamples :: Show a => Parsec String () a -> IO ()
runExamples p = do
    n <- number "n" Nothing
    inputs <- mapM (required . show) [0 .. n - 1]
    limit <- number "limit" (Just 200)
    cap <- number "cap" (Just (traceCap defaultTraceOptions))
    tokens <- number "tokens" (Just 0)
    nonceFile <- readEx "nonce"
    let nonce = maybe "" (filter (not . isSpace)) nonceFile
    -- No user code has run yet. Emptying the file now keeps code that gets
    -- IO past the worker's guard from reading the nonce and printing a
    -- result of its own (issue #32). The nonce is forced first, so that
    -- none of it is still to be read from the file.
    _ <- evaluate (length nonce)
    when (isJust nonceFile) $ writeFile (exPath "nonce") ""
    let o = RunOptions
              { runLimit = if limit <= 0 then Nothing else Just limit
              , runTrace = defaultTraceOptions { traceCap = cap, traceTokens = tokens /= 0 } }
    -- The same text as 'renderRun', one example at a time.
    withBytesOut $ \out -> do
        out (bytes ("@@BEGIN" ++ nonce ++ "@@" ++ runHead))
        sequence_ (zipWith (\sep input -> out (bytes sep) >> runExample o p input >>= evaluate . bytes >>= out)
                           ("" : repeat ",") inputs)
        out (bytes (runTail ++ "@@END" ++ nonce ++ "@@\n"))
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

-- | The text as UTF-8. (No surrogate reaches it: 'jstrS' writes them as
-- U+FFFD, as 'T.pack' would.)
bytes :: String -> B.ByteString
bytes = encodeUtf8 . T.pack

-- | Runs the action with a way to write bytes to standard output, after
-- what is already there. GHC's 'B.hPut' writes a handle's bytes as they
-- are. MicroHs's 'stdout' re-encodes every byte as a character, so there
-- the bytes go through a second, binary, handle on the same output, in
-- 'AppendMode' so that it starts where 'stdout' left off even when that
-- is a file. What was written is flushed even when the action throws (a
-- cancel's interrupt), as 'stdout' would be: the REPL's report of the
-- exception then follows the half-written line, as it always did.
withBytesOut :: ((B.ByteString -> IO ()) -> IO a) -> IO a
withBytesOut body = do
    hFlush stdout
#if defined(__MHS__)
    h <- openBinaryFile "/dev/stdout" AppendMode
    body (B.hPut h) `finally` hClose h
#else
    body (B.hPut stdout) `finally` hFlush stdout
#endif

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
    path = exPath name

exPath :: String -> FilePath
exPath name = "ex/" ++ name

-- | The JSON document for a batch of examples. An exception in the parser
-- or a value is thrown when that example is reached ('runExamples' makes
-- it an example of status @exception@ instead).
renderRun :: Show a => RunOptions -> Parsec String () a -> [String] -> String
renderRun o p inputs =
    runHead ++ commas (map (\input -> uncurry (exampleS input) (runOne o p input)) inputs) runTail

-- | Around the examples of a run, which are separated by commas.
runHead, runTail :: String
runHead = "{\"version\":1,\"phase\":\"run\",\"examples\":["
runTail = "]}"

-- | The JSON object for one example. An exception in the parser or the
-- value is thrown when the text reaches it.
renderExample :: Show a => RunOptions -> Parsec String () a -> String -> String
renderExample o p input = uncurry (exampleS input) (runOne o p input) ""

-- | The JSON object for one example, as 'renderExample' gives it when
-- nothing throws. If the parse, the value's 'show' or the error throws,
-- it is an example of status @exception@ with the exception's text, and
-- with the trace if the trace can be read (it can when only the value
-- throws): otherwise none, and 0 consumed. An asynchronous exception
-- (the interrupt that cancels a run) is not caught.
--
-- The text is evaluated whole before it is returned, so nothing in it
-- can throw once a caller starts to write it.
runExample :: Show a => RunOptions -> Parsec String () a -> String -> IO String
runExample o p input = do
    let (result, tr) = runOne o p input
    -- The trace first: the value throwing leaves it readable.
    t <- attempt (evaluate (forceTrace tr))
    r <- either (return . Left) (const (attempt (evaluate (either forceString forceString result)))) t
    -- The text is built from what was just evaluated, so it can't throw;
    -- this makes sure. If it did, the trace is left out of what follows.
    w <- either (return . Left) (const (attempt (evaluated (exampleS input result tr "")))) r
    case w of
        Right s -> return s
        Left e -> do
            m <- attempt (evaluated (cut 2000 (message e)))
            let text = either (const "an exception, whose text threw another") id m
                kept = either (const Nothing) (const (either (const (Just tr)) (const Nothing) r)) t
            return (thrownS input text kept "")
  where
    evaluated s = evaluate (forceString s) >> return s

-- | The parse of one example: the error object's JSON or the value's
-- 'show' (cut to the limit), and the trace.
runOne :: Show a => RunOptions -> Parsec String () a -> String -> (Either String String, TraceResult)
runOne o p input = (either (\e -> Left (errorJ e "")) (Right . maybe id cut (runLimit o) . show) res, tr)
  where
    (res, tr) = runParserTraced (runTrace o) p () "" input

exampleS :: String -> Either String String -> TraceResult -> ShowS
exampleS input result tr = obj $
    [ ("input", jstrS input)
    , ("status", str (either (const "\"fail\"") (const "\"ok\"") result))
    , ("value", either (const (str "null")) jstrS result)
    ] ++ traceJ (Just tr) ++
    [ ("error", either str (const (str "null")) result)
    , ("truncated", truncatedJ (Just tr))
    ]

thrownS :: String -> String -> Maybe TraceResult -> ShowS
thrownS input text tr = obj $
    [ ("input", jstrS input)
    , ("status", str "\"exception\"")
    , ("value", str "null")
    ] ++ traceJ tr ++
    [ ("error", str "null")
    , ("exception", jstrS text)
    , ("truncated", truncatedJ tr)
    ]

traceJ :: Maybe TraceResult -> [(String, ShowS)]
traceJ tr =
    [ ("consumed", shows (maybe 0 traceConsumed tr))
    , ("spans", arr (map spanJ (spanRows (spanTree (maybe [] traceSpans tr)))))
    , ("attempts", arr (map eventJ (maybe [] traceEvents tr)))
    ]

truncatedJ :: Maybe TraceResult -> ShowS
truncatedJ tr = str (if maybe False traceTruncated tr then "true" else "false")

-- | An exception's text: for 'error', its message alone, which GHC and
-- MicroHs give alike (they add the place differently).
message :: SomeException -> String
message e = case fromException e of
    Just (ErrorCall m) -> m
    Nothing -> displayException e

-- | Runs the action and gives its exception, unless that is asynchronous,
-- which goes on up.
attempt :: IO a -> IO (Either SomeException a)
attempt io = try io >>= either (\e -> if isAsync e then throwIO e else return (Left e)) (return . Right)

-- | Whether an exception is asynchronous: a cancel's 'UserInterrupt'
-- above all. The second test is for MicroHs, whose runtime raises its own
-- 'AsyncException's without the 'SomeAsyncException' around them, so
-- that 'fromException' doesn't find them.
isAsync :: SomeException -> Bool
isAsync e@(SomeException x) =
    isJust (fromException e :: Maybe SomeAsyncException) || isJust (cast x :: Maybe AsyncException)

forceString :: String -> ()
forceString [] = ()
forceString (c : cs) = c `seq` forceString cs

-- | Everything of the trace that the JSON shows.
forceTrace :: TraceResult -> ()
forceTrace t =
    traceConsumed t `seq` traceTruncated t `seq`
    forceList (forceString . evLabel) (traceEvents t) `seq`
    forceList (forceString . spanName) (traceSpans t)
  where
    -- The other fields are strict.
    forceList _ [] = ()
    forceList f (x : xs) = f x `seq` forceList f xs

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
