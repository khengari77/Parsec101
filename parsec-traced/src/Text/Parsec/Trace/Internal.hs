{-# LANGUAGE Safe #-}

-----------------------------------------------------------------------------
-- |
-- Module      :  Text.Parsec.Trace.Internal
-- License     :  BSD-style (see the LICENSE file)
--
-- Parsec101 (parsec-traced): the trace that "Text.Parsec.Prim" threads
-- through 'Text.Parsec.Prim.ParsecT'. Not part of the API; use
-- "Text.Parsec.Trace".
--
-- Two values travel with a parse, both hidden from users:
--
-- * A 'Cursor' goes with the parser state, only along success paths. A
--   parser that backtracks starts again from the cursor it saved together
--   with the state, so spans recorded on an abandoned branch disappear.
--
-- * A 'Log' goes along every path, failures included, and is never taken
--   from a saved value, so nothing recorded in it is lost by backtracking.
--   (A 'catchError' in the underlying monad is not backtracking: its handler
--   starts from the trace saved before the protected parser.)
--
-- Success paths carry both in one 'Trace', failure paths only the 'Log':
-- one argument more than upstream's continuations either way. A parser
-- that recovers from a failure pairs its saved cursor with the failure's
-- log ('resume').
-----------------------------------------------------------------------------

module Text.Parsec.Trace.Internal
    ( TraceOptions(..), defaultTraceOptions
    , EventKind(..), Event(..), Span(..)
    , Cursor(..), emptyCursor
    , Log(..), newLog, offLog, tracing, emit
    , Trace(..), offTrace, resume
    , pushSpan
    ) where

-- | What to record.
data TraceOptions = TraceOptions
    { traceTokens :: !Bool
      -- ^ Also record an event for each token parser ('satisfy', 'string',
      -- …), not only for labels.
    , traceCap    :: !Int
      -- ^ The most events, and separately the most spans, to keep. Past it
      -- the rest are dropped and the result is marked truncated. 0 turns
      -- tracing off.
    }
    deriving ( Eq, Show )

-- | Labels only, and at most 2,000 events and 2,000 spans. In the browser
-- build (MicroHs), printing the trace JSON takes most of a traced run's
-- time, and the JSON grows with the events: for a 1,000-character
-- expression it is 227 KB at this cap, against 716 KB at 10,000. A caller
-- that wants more raises 'traceCap'.
defaultTraceOptions :: TraceOptions
defaultTraceOptions = TraceOptions { traceTokens = False, traceCap = 2000 }

data EventKind
    = EvEnter         -- ^ a labelled parser starts
    | EvOk            -- ^ it succeeds (consumed when 'evEnd' > 'evAt')
    | EvFailEmpty     -- ^ it fails without consuming
    | EvFailConsumed  -- ^ it fails after consuming
    | EvRewind        -- ^ 'Text.Parsec.Prim.try' turns a consumed failure into
                      -- an empty one
    | EvCommit        -- ^ '<|>' skips its right side, because its left side
                      -- failed after consuming
    deriving ( Eq, Ord, Show, Enum, Bounded )

-- | One entry of the attempt log.
--
-- 'evLabel' is the label for 'EvEnter', 'EvOk' and the two failures, the token
-- for token events, and the innermost enclosing label for 'EvRewind' and
-- 'EvCommit' ("" at top level). 'evAt' is where the parser, @try@ or @<|>@
-- started. 'evEnd' is where it stopped: the end for 'EvOk', the error's
-- offset for the others, and 'evAt' for 'EvEnter'.
--
-- Token events ('evToken', recorded only with 'traceTokens') have no
-- 'EvEnter' before them. A one-token parser ('Text.Parsec.Prim.tokenPrim'
-- and those built on it) records 'EvOk' or 'EvFailEmpty', with 'evLabel'
-- the token it saw as it shows it ("" at the end of input). A token-string
-- parser ('Text.Parsec.Prim.tokens', 'Text.Parsec.Char.string') records
-- 'EvOk', 'EvFailEmpty' (first token wrong) or 'EvFailConsumed' (a later
-- one), with 'evLabel' the string it expected, as it shows it.
data Event = Event
    { evKind  :: !EventKind
    , evLabel :: String
    , evAt    :: !Int
    , evEnd   :: !Int
    , evDepth :: !Int
    , evToken :: !Bool
    }
    deriving ( Eq, Show )

-- | A label that succeeded, covering offsets @[spanStart, spanEnd)@.
-- Depth 0 is outermost.
data Span = Span
    { spanName  :: String
    , spanStart :: !Int
    , spanEnd   :: !Int
    , spanDepth :: !Int
    }
    deriving ( Eq, Show )

-- | Travels with the state: restored on backtracking.
data Cursor = Cursor
    { curSpans  :: [Span]   -- ^ newest first: children before their parent
    , curNSpans :: !Int
    , curDepth  :: !Int     -- ^ how many labels enclose the current parser
    , curLabel  :: String   -- ^ the innermost of them, "" if none
    }

emptyCursor :: Cursor
emptyCursor = Cursor [] 0 0 ""

-- | Travels forward along every path.
data Log = Log
    { logEvents    :: [Event]  -- ^ newest first
    , logNEvents   :: !Int
    , logTruncated :: !Bool
    , logCap       :: !Int
    , logTokens    :: !Bool
    }

newLog :: TraceOptions -> Log
newLog o = Log [] 0 False cap (traceTokens o && cap > 0)
  where cap = max 0 (traceCap o)

-- | The log of an untraced run: nothing is recorded, and the combinators
-- take the same paths as upstream parsec. An untraced log never changes.
offLog :: Log
offLog = newLog (TraceOptions False 0)

tracing :: Log -> Bool
tracing l = logCap l > 0
{-# INLINE tracing #-}

-- | Append an event, unless the cap is reached. The event is forced before
-- it is stored, so it keeps no parser state (and no input) alive.
emit :: Event -> Log -> Log
emit e l
    | logNEvents l < logCap l = e `seq`
        l { logEvents = e : logEvents l, logNEvents = logNEvents l + 1 }
    | logTruncated l = l
    | otherwise = l { logTruncated = True }

-- | The trace along a success path.
data Trace = Trace
    { trCursor :: !Cursor
    , trLog    :: !Log
    }

offTrace :: Trace
offTrace = Trace emptyCursor offLog

-- | A parser that saved trace @t@ goes on after a failure whose log is
-- @l@: @t@'s cursor, @l@'s events. Untraced, @l@ is @t@'s own log, so
-- @t@ is reused and nothing is allocated.
resume :: Trace -> Log -> Trace
resume t l
    | tracing l = t { trLog = l }
    | otherwise = t
{-# INLINE resume #-}

-- | Record a span that ends a label at the cursor's depth. Forced before it
-- is stored, as in 'emit'.
pushSpan :: Span -> Cursor -> Log -> Trace
pushSpan sp c l
    | curNSpans c < logCap l = sp `seq`
        Trace c { curSpans = sp : curSpans c, curNSpans = curNSpans c + 1 } l
    | logTruncated l = Trace c l
    | otherwise = Trace c l { logTruncated = True }
