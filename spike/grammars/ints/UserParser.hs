module UserParser (parser) where

import Text.Parsec

-- Comma-separated integers read into Int, the way users often write it.
-- Used only by the QuickCheck tests: Int is 32 bits in the browser build
-- (wasm32) and 64 bits under GHC (review 2 of PR 13).
parser :: Parsec String () [Int]
parser = spaces *> (int `sepBy` (char ',' <* spaces)) <* eof
  where
    int = (read <$> many1 digit <?> "integer") <* spaces
