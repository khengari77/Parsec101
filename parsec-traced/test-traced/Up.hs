{-# LANGUAGE CPP, PackageImports #-}
-- Parsec101: Parsers.inc compiled against upstream parsec 3.1.18.0 (Hackage).
module Up
  ( toParser, withRest, withAll, expr, exprFragments
  , shownResult, runShown, monadShown, exprShown
  ) where

import Control.Monad.Except (catchError, throwError)
import Control.Monad.Reader (ReaderT, ask, local, runReaderT)
import "parsec" Text.Parsec
import "parsec" Text.Parsec.Error (errorMessages, messageString)
import "parsec" Text.Parsec.Expr
import "parsec" Text.Parsec.Language (haskellDef)
import "parsec" Text.Parsec.Pos (updatePosChar)
import "parsec" Text.Parsec.String (Parser)
import qualified "parsec" Text.Parsec.Token as Tok
import RandomParser (P (..))

#include "Parsers.inc"
