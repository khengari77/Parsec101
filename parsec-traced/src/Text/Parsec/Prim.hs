{-# LANGUAGE CPP #-}
{-# LANGUAGE DeriveDataTypeable #-}
{-# LANGUAGE ExistentialQuantification #-}
{-# LANGUAGE FlexibleContexts #-}
{-# LANGUAGE FlexibleInstances #-}
{-# LANGUAGE FunctionalDependencies #-}
{-# LANGUAGE MultiParamTypeClasses #-}
{-# LANGUAGE PolymorphicComponents #-}
{-# LANGUAGE Safe #-}
{-# LANGUAGE StandaloneDeriving #-}
{-# LANGUAGE UndecidableInstances #-}

{-# OPTIONS_GHC -fno-warn-name-shadowing #-}
-- Parsec101: ParsecT's instances stay here, its declaration moved to
-- Text.Parsec.Prim.Internal.
{-# OPTIONS_GHC -Wno-orphans #-}

-----------------------------------------------------------------------------
-- |
-- Module      :  Text.Parsec.Prim
-- Copyright   :  (c) Daan Leijen 1999-2001, (c) Paolo Martini 2007
-- License     :  BSD-style (see the LICENSE file)
--
-- Maintainer  :  derek.a.elkins@gmail.com
-- Stability   :  provisional
-- Portability :  portable
--
-- The primitive parser combinators.
--
-----------------------------------------------------------------------------

{-# OPTIONS_HADDOCK not-home #-}

module Text.Parsec.Prim
    ( unknownError
    , sysUnExpectError
    , unexpected
    , ParsecT
    , runParsecT
    , mkPT
    , Parsec
    , Consumed(..)
    , Reply(..)
    , State(..)
    , parsecMap
    , parserReturn
    , parserBind
    , mergeErrorReply
    , parserFail
    , parserZero
    , parserPlus
    , (<?>)
    , (<|>)
    , label
    , labels
    , lookAhead
    , Stream(..)
    , tokens
    , tokens'
    , try
    , token
    , tokenPrim
    , tokenPrimEx
    , many
    , skipMany
    , manyAccum
    , many1
    , runPT
    , runP
    , runParserT
    , runParser
    , parse
    , parseTest
    , getPosition
    , getInput
    , setPosition
    , setInput
    , getParserState
    , setParserState
    , updateParserState
    , getState
    , putState
    , modifyState
    , setState
    , updateState
    ) where


import Prelude hiding (sequence)
import qualified Data.ByteString.Lazy.Char8 as CL
import qualified Data.ByteString.Char8 as C

import Data.Typeable ( Typeable )

import qualified Data.Text as Text
import qualified Data.Text.Lazy as TextL

-- To define Monoid instance
import qualified Data.List.NonEmpty as NE
import Data.List ( genericReplicate, intercalate )
import Data.Traversable (sequence)
import qualified Data.Functor as Functor ( Functor(..) )
import qualified Data.Semigroup as Semigroup ( Semigroup(..) )
import qualified Data.Monoid as Monoid ( Monoid(..) )

import qualified Control.Applicative as Applicative ( Applicative(..), Alternative(..), liftA2 )
import Control.Monad (MonadPlus (..), ap, void, liftM)
import Control.Monad.Trans (MonadTrans (lift), MonadIO (liftIO))
import Control.Monad.Identity (Identity, runIdentity)
import qualified Control.Monad.Fail as Fail

import Control.Monad.Reader.Class (MonadReader (..))
import Control.Monad.State.Class (MonadState (..))
import Control.Monad.Cont.Class (MonadCont (..))
import Control.Monad.Error.Class (MonadError (..))

import Text.Parsec.Pos
import Text.Parsec.Pos.Internal ( sourceOffset, setSourceOffset )
import Text.Parsec.Error
import Text.Parsec.Prim.Internal ( ParsecT(..), State(..) )
import Text.Parsec.Trace.Internal ( Cursor(..), Log(..), Trace(..), offTrace )
import qualified Text.Parsec.Trace.Internal as T

unknownError :: State s u -> ParseError
unknownError state        = newErrorUnknown (statePos state)

sysUnExpectError :: String -> SourcePos -> Reply s u a
sysUnExpectError msg pos  = Error (newErrorMessage (SysUnExpect msg) pos)

-- | The parser @unexpected msg@ always fails with an unexpected error
-- message @msg@ without consuming any input.
--
-- The parsers 'fail', ('<?>') and @unexpected@ are the three parsers
-- used to generate error messages. Of these, only ('<?>') is commonly
-- used. For an example of the use of @unexpected@, see the definition
-- of 'Text.Parsec.Combinator.notFollowedBy'.

unexpected :: (Stream s m t) => String -> ParsecT s u m a
unexpected msg
    = ParsecT $ \s t _ _ _ eerr ->
      eerr (newErrorMessage (UnExpect msg) (statePos s)) (trLog t)

-- | ParserT monad transformer and Parser type

-- Parsec101: 'ParsecT' and 'State' are declared in
-- "Text.Parsec.Prim.Internal", so that "Text.Parsec.Trace" can run a
-- parser with the trace on. They are exported from here as before.

-- | Low-level unpacking of the ParsecT type. To run your parser, please look to
-- runPT, runP, runParserT, runParser and other such functions.
--
-- Parsec101: runs @p@ untraced. The trace of the parse that calls this is
-- unaffected, and gets nothing from inside @p@.
runParsecT :: Monad m => ParsecT s u m a -> State s u -> m (Consumed (m (Reply s u a)))
{-# INLINABLE runParsecT #-}
runParsecT p s = unParser p s offTrace cok cerr eok eerr
    where cok a s' err _ = return . Consumed . return $ Ok a s' err
          cerr err _ = return . Consumed . return $ Error err
          eok a s' err _ = return . Empty . return $ Ok a s' err
          eerr err _ = return . Empty . return $ Error err

-- | Low-level creation of the ParsecT type. You really shouldn't have to do this.
--
-- Parsec101: @k@ records nothing in the trace. The offset after it is
-- whatever the 'SourcePos' it returns carries.
mkPT :: Monad m => (State s u -> m (Consumed (m (Reply s u a)))) -> ParsecT s u m a
{-# INLINABLE mkPT #-}
mkPT k = mkPTT $ \s t -> do
           cons <- k s
           return $ case cons of
             Consumed mrep -> Consumed (fmap (traced t) mrep)
             Empty mrep -> Empty (fmap (traced t) mrep)
    where traced t (Ok x s' err) = TOk x s' err t
          traced t (Error err) = TError err (trLog t)

-- Parsec101: 'runParsecT' and 'mkPT' with the trace passed through, for
-- the instances below that must leave the continuations to run a parser.
data TReply s u a = TOk a (State s u) ParseError Trace
                  | TError ParseError Log

runParsecTT :: Monad m => ParsecT s u m a -> State s u -> Trace
            -> m (Consumed (m (TReply s u a)))
runParsecTT p s t = unParser p s t cok cerr eok eerr
    where cok a s' err t' = return . Consumed . return $ TOk a s' err t'
          cerr err l' = return . Consumed . return $ TError err l'
          eok a s' err t' = return . Empty . return $ TOk a s' err t'
          eerr err l' = return . Empty . return $ TError err l'

mkPTT :: Monad m => (State s u -> Trace -> m (Consumed (m (TReply s u a))))
      -> ParsecT s u m a
mkPTT k = ParsecT $ \s t cok cerr eok eerr -> do
           cons <- k s t
           case cons of
             Consumed mrep -> do
                       rep <- mrep
                       case rep of
                         TOk x s' err t' -> cok x s' err t'
                         TError err l' -> cerr err l'
             Empty mrep -> do
                       rep <- mrep
                       case rep of
                         TOk x s' err t' -> eok x s' err t'
                         TError err l' -> eerr err l'

type Parsec s u = ParsecT s u Identity

data Consumed a  = Consumed a
                 | Empty !a
    deriving ( Typeable )

data Reply s u a = Ok a !(State s u) ParseError
                 | Error ParseError
    deriving ( Typeable )


-- | The 'Semigroup' instance for 'ParsecT' is used to append the result
-- of several parsers, for example:
--
-- @
-- (many $ char 'a') <> (many $ char 'b')
-- @
--
-- The above will parse a string like @"aabbb"@ and return a successful
-- parse result @"aabbb"@. Compare against the below which will
-- produce a result of @"bbb"@ for the same input:
--
-- @
-- (many $ char 'a') >> (many $ char 'b')
-- (many $ char 'a') *> (many $ char 'b')
-- @
--
-- @since 3.1.12
instance Semigroup.Semigroup a => Semigroup.Semigroup (ParsecT s u m a) where
    -- | Combines two parsers like '*>', '>>' and @do {...;...}@
    --  /but/ also combines their results with (<>) instead of
    --  discarding the first.
    (<>)     = Applicative.liftA2 (Semigroup.<>)

    sconcat  = fmap Semigroup.sconcat . sequence
    stimes b = Semigroup.sconcat . NE.fromList . genericReplicate b

-- | The 'Monoid' instance for 'ParsecT' is used for the same purposes as
-- the 'Semigroup' instance.
--
-- @since 3.1.12
instance ( Monoid.Monoid a
         , Semigroup.Semigroup (ParsecT s u m a)
         ) => Monoid.Monoid (ParsecT s u m a) where
    -- | A parser that always succeeds, consumes no input, and
    --  returns the underlying 'Monoid''s 'mempty' value
    mempty = Applicative.pure Monoid.mempty

    -- | See 'ParsecT''s 'Semigroup.<>' implementation
    mappend = (Semigroup.<>)

    mconcat = Functor.fmap Monoid.mconcat . sequence

instance Functor Consumed where
    fmap f (Consumed x) = Consumed (f x)
    fmap f (Empty x)    = Empty (f x)

instance Functor (Reply s u) where
    fmap f (Ok x s e) = Ok (f x) s e
    fmap _ (Error e) = Error e -- XXX

instance Functor (ParsecT s u m) where
    fmap f p = parsecMap f p

parsecMap :: (a -> b) -> ParsecT s u m a -> ParsecT s u m b
parsecMap f p
    = ParsecT $ \s t cok cerr eok eerr ->
      unParser p s t (cok . f) cerr (eok . f) eerr

instance Applicative.Applicative (ParsecT s u m) where
    pure = parserReturn
    (<*>) = ap -- TODO: Can this be optimized?
    p1 *> p2 = p1 `parserBind` const p2
    p1 <* p2 = do { x1 <- p1 ; void p2 ; return x1 }

instance Applicative.Alternative (ParsecT s u m) where
    empty = mzero
    (<|>) = mplus

    -- TODO: https://github.com/haskell/parsec/issues/179
    -- investigate what's wrong with haddock
    --
    -- many = many
    -- some = many1

instance Monad (ParsecT s u m) where
    return = Applicative.pure
    p >>= f = parserBind p f
    (>>) = (Applicative.*>)
#if !MIN_VERSION_base(4,13,0)
    fail = Fail.fail
#endif

-- | @since 3.1.12.0
instance Fail.MonadFail (ParsecT s u m) where
    fail = parserFail

instance (MonadIO m) => MonadIO (ParsecT s u m) where
    liftIO = lift . liftIO

instance (MonadReader r m) => MonadReader r (ParsecT s u m) where
    ask = lift ask
    local f p = mkPTT $ \s t -> local f (runParsecTT p s t)

-- I'm presuming the user might want a separate, non-backtracking
-- state aside from the Parsec user state.
instance (MonadState s m) => MonadState s (ParsecT s' u m) where
    get = lift get
    put = lift . put

instance (MonadCont m) => MonadCont (ParsecT s u m) where
    callCC f = mkPTT $ \s t ->
          callCC $ \c ->
          runParsecTT (f (\a -> mkPTT $ \s' t' -> c (pack s' t' a))) s t

     where pack s t a= Empty $ return (TOk a s (unknownError s) t)

instance (MonadError e m) => MonadError e (ParsecT s u m) where
    throwError = lift . throwError
    p `catchError` h = mkPTT $ \s t ->
        runParsecTT p s t `catchError` \e ->
            runParsecTT (h e) s t

parserReturn :: a -> ParsecT s u m a
parserReturn x
    = ParsecT $ \s t _ _ eok _ ->
      eok x s (unknownError s) t

parserBind :: ParsecT s u m a -> (a -> ParsecT s u m b) -> ParsecT s u m b
{-# INLINE parserBind #-}
parserBind m k
  = ParsecT $ \s t cok cerr eok eerr ->
    let
        -- consumed-okay case for m
        mcok x s err t
          | errorIsUnknown err = unParser (k x) s t cok cerr cok cerr
          | otherwise =
            let
                 -- if (k x) consumes, those go straight up
                 pcok = cok
                 pcerr = cerr

                 -- if (k x) doesn't consume input, but is okay,
                 -- we still return in the consumed continuation
                 peok x s err' t = cok x s (mergeError err err') t

                 -- if (k x) doesn't consume input, but errors,
                 -- we return the error in the 'consumed-error'
                 -- continuation
                 peerr err' l = cerr (mergeError err err') l
            in  unParser (k x) s t pcok pcerr peok peerr

        -- empty-ok case for m
        meok x s err t
          | errorIsUnknown err = unParser (k x) s t cok cerr eok eerr
          | otherwise =
            let
                -- in these cases, (k x) can return as empty
                pcok = cok
                peok x s err' t = eok x s (mergeError err err') t
                pcerr = cerr
                peerr err' l = eerr (mergeError err err') l
            in  unParser (k x) s t pcok pcerr peok peerr
        -- consumed-error case for m
        mcerr = cerr

        -- empty-error case for m
        meerr = eerr

    in unParser m s t mcok mcerr meok meerr


mergeErrorReply :: ParseError -> Reply s u a -> Reply s u a
mergeErrorReply err1 reply -- XXX where to put it?
    = case reply of
        Ok x state err2 -> Ok x state (mergeError err1 err2)
        Error err2      -> Error (mergeError err1 err2)

parserFail :: String -> ParsecT s u m a
parserFail msg
    = ParsecT $ \s t _ _ _ eerr ->
      eerr (newErrorMessage (Message msg) (statePos s)) (trLog t)

instance MonadPlus (ParsecT s u m) where
    mzero = parserZero
    mplus p1 p2 = parserPlus p1 p2

-- | @parserZero@ always fails without consuming any input. @parserZero@ is defined
-- equal to the 'mzero' member of the 'MonadPlus' class and to the 'Control.Applicative.empty' member
-- of the 'Control.Applicative.Alternative' class.

parserZero :: ParsecT s u m a
parserZero
    = ParsecT $ \s t _ _ _ eerr ->
      eerr (unknownError s) (trLog t)

parserPlus :: ParsecT s u m a -> ParsecT s u m a -> ParsecT s u m a
{-# INLINE parserPlus #-}
parserPlus m n
    = ParsecT $ \s t cok cerr eok eerr ->
      let
          meerr err l' =
              let
                  neok y s' err' t' = eok y s' (mergeError err err') t'
                  neerr err' l'' = eerr (mergeError err err') l''
              in unParser n s (T.resume t l') cok cerr neok neerr
          -- Parsec101: m failed after consuming, so n is skipped. The
          -- continuation is chosen here, not passed as a lazy 'if': a thunk
          -- would keep s, and with it the input, alive while m runs.
          commit err l' = cerr err (T.emit (choiceEvent T.EvCommit at (trCursor t) err) l')
          at = sourceOffset (statePos s)
      in if T.tracing (trLog t)
         then at `seq` unParser m s t cok commit eok meerr
         else unParser m s t cok cerr eok meerr

instance MonadTrans (ParsecT s u) where
    lift amb = ParsecT $ \s t _ _ eok _ -> do
               a <- amb
               eok a s (unknownError s) t

infix  0 <?>
infixr 1 <|>

-- | The parser @p \<?> msg@ behaves as parser @p@, but whenever the
-- parser @p@ fails /without consuming any input/, it replaces expect
-- error messages with the expect error message @msg@.
--
-- This is normally used at the end of a set alternatives where we want
-- to return an error message in terms of a higher level construct
-- rather than returning all possible characters. For example, if the
-- @expr@ parser from the 'try' example would fail, the error
-- message is: '...: expecting expression'. Without the @(\<?>)@
-- combinator, the message would be like '...: expecting \"let\" or
-- letter', which is less friendly.

(<?>) :: (ParsecT s u m a) -> String -> (ParsecT s u m a)
p <?> msg = label p msg

-- | This combinator implements choice. The parser @p \<|> q@ first
-- applies @p@. If it succeeds, the value of @p@ is returned. If @p@
-- fails /without consuming any input/, parser @q@ is tried. This
-- combinator is defined equal to the 'mplus' member of the 'MonadPlus'
-- class and the ('Control.Applicative.<|>') member of 'Control.Applicative.Alternative'.
--
-- The parser is called /predictive/ since @q@ is only tried when
-- parser @p@ didn't consume any input (i.e.. the look ahead is 1).
-- This non-backtracking behaviour allows for both an efficient
-- implementation of the parser combinators and the generation of good
-- error messages.

(<|>) :: (ParsecT s u m a) -> (ParsecT s u m a) -> (ParsecT s u m a)
p1 <|> p2 = mplus p1 p2

-- | A synonym for @\<?>@, but as a function instead of an operator.
label :: ParsecT s u m a -> String -> ParsecT s u m a
label p msg
  = labels p [msg]

labels :: ParsecT s u m a -> [String] -> ParsecT s u m a
labels p msgs =
    ParsecT $ \s t cok cerr eok eerr ->
    let eok' x s' error t' = eok x s' (if errorIsUnknown error
                  then error
                  else setExpectErrors error msgs) t'
        eerr' err l' = eerr (setExpectErrors err msgs) l'

    in if T.tracing (trLog t)
       then traceLabel msgs p s t cok cerr eok' eerr'
       else unParser p s t cok cerr eok' eerr'

 where
   setExpectErrors err []         = setErrorMessage (Expect "") err
   setExpectErrors err [msg]      = setErrorMessage (Expect msg) err
   setExpectErrors err (msg:msgs)
       = foldr (\msg' err' -> addErrorMessage (Expect msg') err')
         (setErrorMessage (Expect msg) err) msgs

-- | Parsec101: a label, traced: record the attempt, and on success a span.
-- Kept out of 'labels', so that 'labels' stays as small as upstream's and
-- is inlined as upstream's is.
traceLabel :: [String] -> ParsecT s u m a -> State s u -> Trace
           -> (a -> State s u -> ParseError -> Trace -> m b) -> (ParseError -> Log -> m b)
           -> (a -> State s u -> ParseError -> Trace -> m b) -> (ParseError -> Log -> m b)
           -> m b
{-# NOINLINE traceLabel #-}
traceLabel msgs p s t@(Trace c l) cok cerr eok eerr
    | null name = unParser p s t cok cerr eok eerr
    | otherwise = at `seq` unParser p s inner tcok tcerr teok teerr
  where
    name = intercalate " or " (filter (not . null) msgs)
    at = sourceOffset (statePos s)
    d = curDepth c
    ev k end = T.Event k name at end d False
    leave s' (Trace c' l') =
        let end = sourceOffset (statePos s')
        in T.pushSpan (T.Span name at end d)
                      c' { curDepth = d, curLabel = curLabel c }
                      (T.emit (ev T.EvOk end) l')
    tcok x s' err t' = cok x s' err (leave s' t')
    teok x s' err t' = eok x s' err (leave s' t')
    tcerr err l' = cerr err (T.emit (ev T.EvFailConsumed (errorOffset err)) l')
    teerr err l' = eerr err (T.emit (ev T.EvFailEmpty (errorOffset err)) l')
    inner = Trace c { curDepth = d + 1, curLabel = name } (T.emit (ev T.EvEnter at) l)

-- TODO: There should be a stronger statement that can be made about this

-- | An instance of @Stream@ has stream type @s@, underlying monad @m@ and token type @t@ determined by the stream
--
-- Some rough guidelines for a \"correct\" instance of Stream:
--
--    * unfoldM uncons gives the [t] corresponding to the stream
--
--    * A @Stream@ instance is responsible for maintaining the \"position within the stream\" in the stream state @s@.  This is trivial unless you are using the monad in a non-trivial way.

class (Monad m) => Stream s m t | s -> t where
    uncons :: s -> m (Maybe (t,s))

instance (Monad m) => Stream [tok] m tok where
    uncons []     = return $ Nothing
    uncons (t:ts) = return $ Just (t,ts)
    {-# INLINE uncons #-}


instance (Monad m) => Stream CL.ByteString m Char where
    uncons = return . CL.uncons

instance (Monad m) => Stream C.ByteString m Char where
    uncons = return . C.uncons

instance (Monad m) => Stream Text.Text m Char where
    uncons = return . Text.uncons
    {-# INLINE uncons #-}

instance (Monad m) => Stream TextL.Text m Char where
    uncons = return . TextL.uncons
    {-# INLINE uncons #-}


tokens :: (Stream s m t, Eq t)
       => ([t] -> String)      -- Pretty print a list of tokens
       -> (SourcePos -> [t] -> SourcePos)
       -> [t]                  -- List of tokens to parse
       -> ParsecT s u m [t]
{-# INLINE tokens #-}
tokens _ _ []
    = ParsecT $ \s t _ _ eok _ ->
      eok [] s (unknownError s) t
tokens showTokens nextposs tts@(tok:toks)
    = ParsecT $ \(State input pos u) t cok cerr _eok eerr ->
    let
        -- The log is forced before it is passed on: a lazy one is a thunk
        -- per failed match, holding t and pos.
        note k = tokenEvent k (showTokens tts) pos (sourceOffset pos) t
        failWith k c err
            | logTokens (trLog t) = let l = note k in l `seq` c err l
            | otherwise = c err (trLog t)
        errEof = (setErrorMessage (Expect (showTokens tts))
                  (newErrorMessage (SysUnExpect "") pos))

        errExpect x = (setErrorMessage (Expect (showTokens tts))
                       (newErrorMessage (SysUnExpect (showTokens [x])) pos))

        walk []     rs = ok rs
        walk (t:ts) rs = do
          sr <- uncons rs
          case sr of
            Nothing                 -> failWith T.EvFailConsumed cerr errEof
            Just (x,xs) | t == x    -> walk ts xs
                        | otherwise -> failWith T.EvFailConsumed cerr (errExpect x)

        ok rs = let end = sourceOffset pos + length tts
                    pos' = withOffset end (nextposs pos tts)
                    s' = State rs pos' u
                    t' = if logTokens (trLog t)
                         then t { trLog = tokenEvent T.EvOk (showTokens tts) pos end t }
                         else t
                in seq t' $ cok tts s' (newErrorUnknown pos') t'
    in do
        sr <- uncons input
        case sr of
            Nothing         -> failWith T.EvFailEmpty eerr errEof
            Just (x,xs)
                | tok == x  -> walk toks xs
                | otherwise -> failWith T.EvFailEmpty eerr (errExpect x)

-- | Like 'tokens', but doesn't consume matching prefix.
--
-- @since 3.1.16.0
tokens' :: (Stream s m t, Eq t)
       => ([t] -> String)      -- Pretty print a list of tokens
       -> (SourcePos -> [t] -> SourcePos)
       -> [t]                  -- List of tokens to parse
       -> ParsecT s u m [t]
{-# INLINE tokens' #-}
tokens' _ _ []
    = ParsecT $ \s t _ _ eok _ ->
      eok [] s (unknownError s) t
tokens' showTokens nextposs tts@(tok:toks)
    = ParsecT $ \(State input pos u) t cok _cerr _eok eerr ->
    let
        -- The log is forced before it is passed on: a lazy one is a thunk
        -- per failed match, holding t and pos.
        note k = tokenEvent k (showTokens tts) pos (sourceOffset pos) t
        failWith k c err
            | logTokens (trLog t) = let l = note k in l `seq` c err l
            | otherwise = c err (trLog t)
        errEof = (setErrorMessage (Expect (showTokens tts))
                  (newErrorMessage (SysUnExpect "") pos))

        errExpect x = (setErrorMessage (Expect (showTokens tts))
                       (newErrorMessage (SysUnExpect (showTokens [x])) pos))

        walk []     rs = ok rs
        walk (t:ts) rs = do
          sr <- uncons rs
          case sr of
            Nothing                 -> failWith T.EvFailEmpty eerr errEof
            Just (x,xs) | t == x    -> walk ts xs
                        | otherwise -> failWith T.EvFailEmpty eerr (errExpect x)

        ok rs = let end = sourceOffset pos + length tts
                    pos' = withOffset end (nextposs pos tts)
                    s' = State rs pos' u
                    t' = if logTokens (trLog t)
                         then t { trLog = tokenEvent T.EvOk (showTokens tts) pos end t }
                         else t
                in seq t' $ cok tts s' (newErrorUnknown pos') t'
    in do
        sr <- uncons input
        case sr of
            Nothing         -> failWith T.EvFailEmpty eerr errEof
            Just (x,xs)
                | tok == x  -> walk toks xs
                | otherwise -> failWith T.EvFailEmpty eerr (errExpect x)

-- | The parser @try p@ behaves like parser @p@, except that it
-- pretends that it hasn't consumed any input when an error occurs.
--
-- This combinator is used whenever arbitrary look ahead is needed.
-- Since it pretends that it hasn't consumed any input when @p@ fails,
-- the ('<|>') combinator will try its second alternative even when the
-- first parser failed while consuming input.
--
-- The @try@ combinator can for example be used to distinguish
-- identifiers and reserved words. Both reserved words and identifiers
-- are a sequence of letters. Whenever we expect a certain reserved
-- word where we can also expect an identifier we have to use the @try@
-- combinator. Suppose we write:
--
-- >  expr        = letExpr <|> identifier <?> "expression"
-- >
-- >  letExpr     = do{ string "let"; ... }
-- >  identifier  = many1 letter
--
-- If the user writes \"lexical\", the parser fails with: @unexpected
-- \'x\', expecting \'t\' in \"let\"@. Indeed, since the ('<|>') combinator
-- only tries alternatives when the first alternative hasn't consumed
-- input, the @identifier@ parser is never tried (because the prefix
-- \"le\" of the @string \"let\"@ parser is already consumed). The
-- right behaviour can be obtained by adding the @try@ combinator:
--
-- >  expr        = letExpr <|> identifier <?> "expression"
-- >
-- >  letExpr     = do{ try (string "let"); ... }
-- >  identifier  = many1 letter

try :: ParsecT s u m a -> ParsecT s u m a
try p =
    ParsecT $ \s t cok _ eok eerr ->
    if T.tracing (trLog t)
    then -- Parsec101: rewind keeps the offset, not s (and the input).
         let at = sourceOffset (statePos s)
             rewind err l' = eerr err (T.emit (choiceEvent T.EvRewind at (trCursor t) err) l')
         in at `seq` unParser p s t cok rewind eok eerr
    else unParser p s t cok eerr eok eerr

-- | @lookAhead p@ parses @p@ without consuming any input.
--
-- If @p@ fails and consumes some input, so does @lookAhead@. Combine with 'try'
-- if this is undesirable.

lookAhead :: (Stream s m t) => ParsecT s u m a -> ParsecT s u m a
lookAhead p =
    ParsecT $ \s t _ cerr eok eerr -> do
        let eok' a _ _ t' = eok a s (newErrorUnknown (statePos s)) (T.resume t (trLog t'))
        unParser p s t eok' cerr eok' eerr

-- | The parser @token showTok posFromTok testTok@ accepts a token @t@
-- with result @x@ when the function @testTok t@ returns @'Just' x@. The
-- source position of the @t@ should be returned by @posFromTok t@ and
-- the token can be shown using @showTok t@.
--
-- This combinator is expressed in terms of 'tokenPrim'.
-- It is used to accept user defined token streams. For example,
-- suppose that we have a stream of basic tokens tupled with source
-- positions. We can then define a parser that accepts single tokens as:
--
-- >  mytoken x
-- >    = token showTok posFromTok testTok
-- >    where
-- >      showTok (pos,t)     = show t
-- >      posFromTok (pos,t)  = pos
-- >      testTok (pos,t)     = if x == t then Just t else Nothing

token :: (Stream s Identity t)
      => (t -> String)            -- ^ Token pretty-printing function.
      -> (t -> SourcePos)         -- ^ Computes the position of a token.
      -> (t -> Maybe a)           -- ^ Matching function for the token to parse.
      -> Parsec s u a
{-# INLINABLE token #-}
token showToken tokpos test = tokenPrim showToken nextpos test
    where
        nextpos _ tok ts = case runIdentity (uncons ts) of
                             Nothing -> tokpos tok
                             Just (tok',_) -> tokpos tok'

-- | The parser @tokenPrim showTok nextPos testTok@ accepts a token @t@
-- with result @x@ when the function @testTok t@ returns @'Just' x@. The
-- token can be shown using @showTok t@. The position of the /next/
-- token should be returned when @nextPos@ is called with the current
-- source position @pos@, the current token @t@ and the rest of the
-- tokens @toks@, @nextPos pos t toks@.
--
-- This is the most primitive combinator for accepting tokens. For
-- example, the 'Text.Parsec.Char.char' parser could be implemented as:
--
-- >  char c
-- >    = tokenPrim showChar nextPos testChar
-- >    where
-- >      showChar x        = "'" ++ x ++ "'"
-- >      testChar x        = if x == c then Just x else Nothing
-- >      nextPos pos x xs  = updatePosChar pos x

tokenPrim :: (Stream s m t)
          => (t -> String)                      -- ^ Token pretty-printing function.
          -> (SourcePos -> t -> s -> SourcePos) -- ^ Next position calculating function.
          -> (t -> Maybe a)                     -- ^ Matching function for the token to parse.
          -> ParsecT s u m a
{-# INLINE tokenPrim #-}
tokenPrim showToken nextpos test = tokenPrimEx showToken nextpos Nothing test

tokenPrimEx :: (Stream s m t)
            => (t -> String)
            -> (SourcePos -> t -> s -> SourcePos)
            -> Maybe (SourcePos -> t -> s -> u -> u)
            -> (t -> Maybe a)
            -> ParsecT s u m a
{-# INLINE tokenPrimEx #-}
tokenPrimEx showToken nextpos Nothing test
  = ParsecT $ \(State input pos user) t cok _cerr _eok eerr -> do
      r <- uncons input
      case r of
        Nothing -> let l' = tokenFail "" pos t
                   in seq l' $ eerr (unexpectError "" pos) l'
        Just (c,cs)
         -> case test c of
              Just x -> let newpos = tokenPos pos (nextpos pos c cs)
                            newstate = State cs newpos user
                            t' = tokenOk (showToken c) pos newpos t
                        in seq newpos $ seq newstate $ seq t' $
                           cok x newstate (newErrorUnknown newpos) t'
              Nothing -> let l' = tokenFail (showToken c) pos t
                         in seq l' $ eerr (unexpectError (showToken c) pos) l'
tokenPrimEx showToken nextpos (Just nextState) test
  = ParsecT $ \(State input pos user) t cok _cerr _eok eerr -> do
      r <- uncons input
      case r of
        Nothing -> let l' = tokenFail "" pos t
                   in seq l' $ eerr (unexpectError "" pos) l'
        Just (c,cs)
         -> case test c of
              Just x -> let newpos = tokenPos pos (nextpos pos c cs)
                            newUser = nextState pos c cs user
                            newstate = State cs newpos newUser
                            t' = tokenOk (showToken c) pos newpos t
                        in seq newpos $ seq newstate $ seq t' $
                           cok x newstate (newErrorUnknown newpos) t'
              Nothing -> let l' = tokenFail (showToken c) pos t
                         in seq l' $ eerr (unexpectError (showToken c) pos) l'

unexpectError :: String -> SourcePos -> ParseError
unexpectError msg pos = newErrorMessage (SysUnExpect msg) pos

-- Parsec101: the trace helpers.

-- | One token consumed: the offset advances by one, whatever position the
-- user's next-position function computed. 'updatePosChar' already did it,
-- in which case the position is not copied.
tokenPos :: SourcePos -> SourcePos -> SourcePos
tokenPos old new = withOffset (sourceOffset old + 1) new
{-# INLINE tokenPos #-}

-- | Record a token event, if token events are on.
tokenEvent :: T.EventKind -> String -> SourcePos -> Int -> Trace -> Log
tokenEvent k lbl pos end (Trace c l)
    | logTokens l = T.emit (T.Event k lbl (sourceOffset pos) end (curDepth c) True) l
    | otherwise = l
{-# INLINE tokenEvent #-}

-- | A token parser succeeded, from @pos@ to @newpos@.
tokenOk :: String -> SourcePos -> SourcePos -> Trace -> Trace
tokenOk lbl pos newpos t
    | logTokens (trLog t) = t { trLog = tokenEvent T.EvOk lbl pos (sourceOffset newpos) t }
    | otherwise = t
{-# INLINE tokenOk #-}

tokenFail :: String -> SourcePos -> Trace -> Log
tokenFail lbl pos = tokenEvent T.EvFailEmpty lbl pos (sourceOffset pos)
{-# INLINE tokenFail #-}

-- | A 'T.EvRewind' or 'T.EvCommit' for the @try@ or @<|>@ that started at
-- offset @at@ and saw error @err@.
choiceEvent :: T.EventKind -> Int -> Cursor -> ParseError -> T.Event
choiceEvent k at c err =
    T.Event k (curLabel c) at (errorOffset err) (curDepth c) False

-- | The position with offset @o@, copied only if its offset is not @o@.
withOffset :: Int -> SourcePos -> SourcePos
withOffset o p
    | sourceOffset p == o = p
    | otherwise = setSourceOffset o p
{-# INLINE withOffset #-}

errorOffset :: ParseError -> Int
errorOffset = sourceOffset . errorPos


-- | @many p@ applies the parser @p@ /zero/ or more times. Returns a
--    list of the returned values of @p@.
--
-- >  identifier  = do{ c  <- letter
-- >                  ; cs <- many (alphaNum <|> char '_')
-- >                  ; return (c:cs)
-- >                  }

many :: ParsecT s u m a -> ParsecT s u m [a]
many p
  = do xs <- manyAccum (:) p
       return (reverse xs)

-- | @many1 p@ applies the parser @p@ /one/ or more times. Returns a
-- list of the returned values of @p@.
--
-- >  word  = many1 letter

many1 :: ParsecT s u m a -> ParsecT s u m [a]
{-# INLINABLE many1 #-}
many1 p = do{ x <- p; xs <- many p; return (x:xs) }

-- | @skipMany p@ applies the parser @p@ /zero/ or more times, skipping
-- its result.
--
-- >  spaces  = skipMany space

skipMany :: ParsecT s u m a -> ParsecT s u m ()
skipMany p
  = do _ <- manyAccum (\_ _ -> []) p
       return ()

manyAccum :: (a -> [a] -> [a])
          -> ParsecT s u m a
          -> ParsecT s u m [a]
manyAccum acc p =
    ParsecT $ \s t cok cerr eok _eerr ->
    let walk xs x s' _err t' =
            unParser p s' t'
              (seq xs $ walk $ acc x xs)  -- consumed-ok
              cerr                        -- consumed-err
              manyErr                     -- empty-ok
              (\e l' -> cok (acc x xs) s' e (T.resume t' l')) -- empty-err
    in unParser p s t (walk []) cerr manyErr (\e l' -> eok [] s e (T.resume t l'))

manyErr :: a
manyErr = error "Text.ParserCombinators.Parsec.Prim.many: combinator 'many' is applied to a parser that accepts an empty string."


-- < Running a parser: monadic (runPT) and pure (runP)

runPT :: (Stream s m t)
      => ParsecT s u m a -> u -> SourceName -> s -> m (Either ParseError a)
{-# INLINABLE runPT #-}
runPT p u name s
    = do res <- runParsecT p (State s (initialPos name) u)
         r <- parserReply res
         case r of
           Ok x _ _  -> return (Right x)
           Error err -> return (Left err)
    where
        parserReply res
            = case res of
                Consumed r -> r
                Empty    r -> r

runP :: (Stream s Identity t)
     => Parsec s u a -> u -> SourceName -> s -> Either ParseError a
runP p u name s = runIdentity $ runPT p u name s

-- | The most general way to run a parser. @runParserT p state filePath
-- input@ runs parser @p@ on the input list of tokens @input@,
-- obtained from source @filePath@ with the initial user state @st@.
-- The @filePath@ is only used in error messages and may be the empty
-- string. Returns a computation in the underlying monad @m@ that return either a 'ParseError' ('Left') or a
-- value of type @a@ ('Right').

runParserT :: (Stream s m t)
           => ParsecT s u m a -> u -> SourceName -> s -> m (Either ParseError a)
runParserT = runPT

-- | The most general way to run a parser over the Identity monad. @runParser p state filePath
-- input@ runs parser @p@ on the input list of tokens @input@,
-- obtained from source @filePath@ with the initial user state @st@.
-- The @filePath@ is only used in error messages and may be the empty
-- string. Returns either a 'ParseError' ('Left') or a
-- value of type @a@ ('Right').
--
-- >  parseFromFile p fname
-- >    = do{ input <- readFile fname
-- >        ; return (runParser p () fname input)
-- >        }

runParser :: (Stream s Identity t)
          => Parsec s u a -> u -> SourceName -> s -> Either ParseError a
runParser = runP

-- | @parse p filePath input@ runs a parser @p@ over Identity without user
-- state. The @filePath@ is only used in error messages and may be the
-- empty string. Returns either a 'ParseError' ('Left')
-- or a value of type @a@ ('Right').
--
-- >  main    = case (parse numbers "" "11, 2, 43") of
-- >             Left err  -> print err
-- >             Right xs  -> print (sum xs)
-- >
-- >  numbers = commaSep integer

parse :: (Stream s Identity t)
      => Parsec s () a -> SourceName -> s -> Either ParseError a
parse p = runP p ()

-- | The expression @parseTest p input@ applies a parser @p@ against
-- input @input@ and prints the result to stdout. Used for testing
-- parsers.

parseTest :: (Stream s Identity t, Show a)
          => Parsec s () a -> s -> IO ()
parseTest p input
    = case parse p "" input of
        Left err -> do putStr "parse error at "
                       print err
        Right x  -> print x

-- < Parser state combinators

-- | Returns the current source position. See also 'SourcePos'.

getPosition :: (Monad m) => ParsecT s u m SourcePos
getPosition = do state <- getParserState
                 return (statePos state)

-- | Returns the current input

getInput :: (Monad m) => ParsecT s u m s
getInput = do state <- getParserState
              return (stateInput state)

-- | @setPosition pos@ sets the current source position to @pos@.

setPosition :: (Monad m) => SourcePos -> ParsecT s u m ()
setPosition pos
    = do _ <- updateParserState (\(State input old user) ->
                State input (setSourceOffset (sourceOffset old) pos) user)
         return ()

-- | @setInput input@ continues parsing with @input@. The 'getInput' and
-- @setInput@ functions can for example be used to deal with #include
-- files.

setInput :: (Monad m) => s -> ParsecT s u m ()
setInput input
    = do _ <- updateParserState (\(State _ pos user) -> State input pos user)
         return ()

-- | Returns the full parser state as a 'State' record.

getParserState :: (Monad m) => ParsecT s u m (State s u)
getParserState = updateParserState id

-- | @setParserState st@ set the full parser state to @st@.

setParserState :: (Monad m) => State s u -> ParsecT s u m (State s u)
setParserState st = updateParserState (const st)

-- | @updateParserState f@ applies function @f@ to the parser state.

updateParserState :: (State s u -> State s u) -> ParsecT s u m (State s u)
updateParserState f =
    ParsecT $ \s t _ _ eok _ ->
    let s' = f s
    in eok s' s' (unknownError s') t

-- < User state combinators

-- | Returns the current user state.

getState :: (Monad m) => ParsecT s u m u
getState = stateUser `liftM` getParserState

-- | @putState st@ set the user state to @st@.

putState :: (Monad m) => u -> ParsecT s u m ()
putState u = do _ <- updateParserState $ \s -> s { stateUser = u }
                return ()

-- | @modifyState f@ applies function @f@ to the user state. Suppose
-- that we want to count identifiers in a source, we could use the user
-- state as:
--
-- >  expr  = do{ x <- identifier
-- >            ; modifyState (+1)
-- >            ; return (Id x)
-- >            }

modifyState :: (Monad m) => (u -> u) -> ParsecT s u m ()
modifyState f = do _ <- updateParserState $ \s -> s { stateUser = f (stateUser s) }
                   return ()

-- XXX Compat

-- | An alias for putState for backwards compatibility.

setState :: (Monad m) => u -> ParsecT s u m ()
setState = putState

-- | An alias for modifyState for backwards compatibility.

updateState :: (Monad m) => (u -> u) -> ParsecT s u m ()
updateState = modifyState
