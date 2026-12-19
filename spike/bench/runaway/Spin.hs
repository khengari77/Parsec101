module UserParser (parser) where

import Text.Parsec

-- Runs forever in constant space: only the wall-clock timeout stops it.
parser :: Parsec String () Int
parser = return (length [1 :: Integer ..])
