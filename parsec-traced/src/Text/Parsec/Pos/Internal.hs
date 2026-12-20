{-# LANGUAGE Safe #-}

-----------------------------------------------------------------------------
-- |
-- Module      :  Text.Parsec.Pos.Internal
-- License     :  BSD-style (see the LICENSE file)
--
-- Parsec101 (parsec-traced): the representation of 'SourcePos', with the
-- hidden code-point offset that the trace uses. Not part of parsec's API;
-- "Text.Parsec.Pos" exports the type abstractly, as upstream does.
--
-- The offset counts the tokens (for 'String' input, code points) consumed
-- from the start of the input. Only "Text.Parsec.Prim" advances it, in
-- 'Text.Parsec.Prim.tokenPrimEx' and 'Text.Parsec.Prim.tokens', so it is
-- right whatever next-position function the user supplies. Every other
-- function carries it along unchanged.
--
-- 'Eq', 'Ord', 'Show' and 'Data' ignore the offset: they behave exactly as
-- upstream's derived instances over (name, line, column).
-----------------------------------------------------------------------------

module Text.Parsec.Pos.Internal
    ( SourceName, Line, Column
    , SourcePos(..)
    , sourceOffset, setSourceOffset
    ) where

import Data.Data
    ( Data(..), Constr, DataType, Fixity(Prefix), mkConstr, mkDataType )
import Data.Typeable (Typeable)

type SourceName = String
type Line       = Int
type Column     = Int

-- | Name, line, column, and the hidden offset (last).
data SourcePos  = SourcePos SourceName !Line !Column !Int
    deriving ( Typeable )

-- | The number of tokens consumed before this position.
sourceOffset :: SourcePos -> Int
sourceOffset (SourcePos _ _ _ o) = o

setSourceOffset :: Int -> SourcePos -> SourcePos
setSourceOffset o (SourcePos name line column _) = SourcePos name line column o

instance Eq SourcePos where
  SourcePos n1 l1 c1 _ == SourcePos n2 l2 c2 _ = (n1, l1, c1) == (n2, l2, c2)

instance Ord SourcePos where
  compare (SourcePos n1 l1 c1 _) (SourcePos n2 l2 c2 _) =
    compare (n1, l1, c1) (n2, l2, c2)

instance Show SourcePos where
  show (SourcePos name line column _)
    | null name = showLineColumn
    | otherwise = "\"" ++ name ++ "\" " ++ showLineColumn
    where
      showLineColumn    = "(line " ++ show line ++
                          ", column " ++ show column ++
                          ")"

-- | As upstream's derived instance: one constructor with three fields, in
-- the type "Text.Parsec.Pos.SourcePos". Rebuilding keeps the offset;
-- 'gunfold' builds offset 0.
instance Data SourcePos where
  gfoldl k z (SourcePos name line column o) =
    z (\n l c -> SourcePos n l c o) `k` name `k` line `k` column
  gunfold k z _ = k (k (k (z (\n l c -> SourcePos n l c 0))))
  toConstr _ = sourcePosConstr
  dataTypeOf _ = sourcePosDataType

sourcePosConstr :: Constr
sourcePosConstr = mkConstr sourcePosDataType "SourcePos" [] Prefix

sourcePosDataType :: DataType
sourcePosDataType = mkDataType "Text.Parsec.Pos.SourcePos" [sourcePosConstr]
