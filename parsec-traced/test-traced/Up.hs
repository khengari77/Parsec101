{-# LANGUAGE CPP, PackageImports #-}
-- Parsec101: Parsers.inc compiled against upstream parsec 3.1.18.0 (Hackage).
module Up (toParser, withRest, expr, exprFragments, runShown, exprShown) where

import "parsec" Text.Parsec
import "parsec" Text.Parsec.Expr
import "parsec" Text.Parsec.Language (haskellDef)
import "parsec" Text.Parsec.String (Parser)
import qualified "parsec" Text.Parsec.Token as Tok
import RandomParser (P (..))

#include "Parsers.inc"
