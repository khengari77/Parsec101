{-# LANGUAGE CPP, PackageImports #-}
-- Parsec101: Parsers.inc compiled against parsec-traced, the fork.
module Fork (toParser, withRest, expr, exprFragments, runShown, exprShown) where

import "parsec-traced" Text.Parsec
import "parsec-traced" Text.Parsec.Expr
import "parsec-traced" Text.Parsec.Language (haskellDef)
import "parsec-traced" Text.Parsec.String (Parser)
import qualified "parsec-traced" Text.Parsec.Token as Tok
import RandomParser (P (..))

#include "Parsers.inc"
