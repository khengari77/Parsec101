{-# LANGUAGE FlexibleContexts #-}
{-# LANGUAGE Safe #-}

-----------------------------------------------------------------------------
-- |
-- Module      :  Text.Parsec.Trace
-- License     :  BSD-style (see the LICENSE file)
--
-- Parsec101 (parsec-traced): run a parser and get, besides its result, a
-- trace of how it ran. Parsers need no change: the trace is recorded by
-- the combinators of "Text.Parsec.Prim" as they run.
--
-- The trace has two parts:
--
-- * __Spans__, one for each 'Text.Parsec.label' (or @\<?>@) that succeeded
--   on the path to the final result. Labels on branches that were
--   abandoned by backtracking leave no span.
--
-- * __Events__, the attempt log: every labelled attempt and how it ended,
--   and every @try@ that rewound and every @\<|>@ that committed, on every
--   path, abandoned branches included.
--
-- Offsets count tokens from the start of the input: code points, for
-- 'String' input. 'Event' says what each event records.
--
-- Known limits: a parser built with 'Text.Parsec.Prim.mkPT', or run with
-- 'Text.Parsec.Prim.runParsecT', records nothing; 'Text.Parsec.setInput'
-- does not change the offset, and a position stored with
-- 'Text.Parsec.setParserState' or 'Text.Parsec.updateParserState' brings
-- its own offset (0, if made with 'Text.Parsec.Pos.newPos'); and a
-- 'Control.Monad.Error.Class.catchError' in the underlying monad drops the
-- events of the parser it protects, since its handler starts from the
-- trace saved before that parser.
-----------------------------------------------------------------------------

module Text.Parsec.Trace
    ( -- * Running with a trace
      runParserTraced
    , runPTTraced
    , TraceResult(..)
      -- * Options
    , TraceOptions(..)
    , defaultTraceOptions
      -- * The trace
    , Span(..)
    , Event(..)
    , EventKind(..)
    , errorOffset
    ) where

import Data.Functor.Identity ( Identity, runIdentity )

import Text.Parsec.Error ( ParseError, errorPos )
import Text.Parsec.Pos ( SourceName, initialPos )
import Text.Parsec.Pos.Internal ( sourceOffset )
import Text.Parsec.Prim ( Stream )
import Text.Parsec.Prim.Internal ( ParsecT(..), State(..) )
import Text.Parsec.Trace.Internal

data TraceResult = TraceResult
    { traceSpans     :: [Span]
      -- ^ In the order the labels finished: each span comes after the
      -- spans inside it, and before those that start after it. Empty when
      -- the parse failed.
    , traceEvents    :: [Event]
      -- ^ In the order they happened.
    , traceTruncated :: Bool
      -- ^ The cap in 'TraceOptions' was reached and some events or spans
      -- were dropped.
    , traceConsumed  :: Int
      -- ^ The offset where the parse stopped: after the result on success,
      -- the error's offset on failure.
    }
    deriving ( Eq, Show )

-- | Like 'Text.Parsec.runParser', with a trace.
runParserTraced :: Stream s Identity t
                => TraceOptions -> ParsecT s u Identity a -> u -> SourceName -> s
                -> (Either ParseError a, TraceResult)
runParserTraced o p u name s = runIdentity (runPTTraced o p u name s)

-- | Like 'Text.Parsec.runPT', with a trace.
runPTTraced :: (Monad m, Stream s m t)
            => TraceOptions -> ParsecT s u m a -> u -> SourceName -> s
            -> m (Either ParseError a, TraceResult)
runPTTraced o p u name s =
    unParser p (State s (initialPos name) u) (Trace emptyCursor (newLog o)) ok bad ok bad
  where
    ok x s' _ (Trace c l) = return (Right x, result (curSpans c) l (sourceOffset (statePos s')))
    bad err l = return (Left err, result [] l (errorOffset err))
    result spans l end = TraceResult
        { traceSpans = reverse spans
        , traceEvents = reverse (logEvents l)
        , traceTruncated = logTruncated l
        , traceConsumed = end
        }

-- | The offset of an error's position.
errorOffset :: ParseError -> Int
errorOffset = sourceOffset . errorPos
