module UserParser (parser) where

-- Golden case: the cap (the file `cap`) cuts the trace, which is then
-- marked truncated; the result itself is complete.

import Text.Parsec

parser :: Parsec String () [String]
parser = many1 (many1 digit <?> "number") `sepBy` (char ',' <?> "comma") >>= \ns -> concat ns <$ eof
