{-# LANGUAGE DeriveDataTypeable #-}
{-# LANGUAGE PolymorphicComponents #-}
{-# LANGUAGE Safe #-}

-----------------------------------------------------------------------------
-- |
-- Module      :  Text.Parsec.Prim.Internal
-- Copyright   :  (c) Daan Leijen 1999-2001, (c) Paolo Martini 2007
-- License     :  BSD-style (see the LICENSE file)
--
-- Parsec101 (parsec-traced): the declarations of 'ParsecT' and 'State',
-- moved here from "Text.Parsec.Prim" so that "Text.Parsec.Trace" can see
-- 'ParsecT''s constructor. Not part of the API: "Text.Parsec.Prim"
-- exports 'ParsecT' abstractly and 'State' in full, as upstream does.
-----------------------------------------------------------------------------

module Text.Parsec.Prim.Internal
    ( ParsecT(..)
    , State(..)
    ) where

import Data.Typeable ( Typeable )

import Text.Parsec.Pos ( SourcePos )
import Text.Parsec.Error ( ParseError )
import Text.Parsec.Trace.Internal ( Cursor, Log )

-- | @ParsecT s u m a@ is a parser with stream type @s@, user state type @u@,
-- underlying monad @m@ and return type @a@.  Parsec is strict in the user state.
-- If this is undesirable, simply use a data type like @data Box a = Box a@ and
-- the state type @Box YourStateType@ to add a level of indirection.
--
-- Parsec101: besides the state, a parser takes and passes on the hidden
-- trace of "Text.Parsec.Trace.Internal": a 'Cursor' along the success
-- paths only (so backtracking restores it with the state) and a 'Log'
-- along every path (so backtracking keeps what it recorded).
newtype ParsecT s u m a
    = ParsecT {unParser :: forall b .
                 State s u
              -> Cursor
              -> Log
              -> (a -> State s u -> Cursor -> ParseError -> Log -> m b) -- consumed ok
              -> (ParseError -> Log -> m b)                             -- consumed err
              -> (a -> State s u -> Cursor -> ParseError -> Log -> m b) -- empty ok
              -> (ParseError -> Log -> m b)                             -- empty err
              -> m b
             }
     deriving ( Typeable )


data State s u = State {
      stateInput :: s,
      statePos   :: !SourcePos,
      stateUser  :: !u
    }
    deriving ( Typeable )
