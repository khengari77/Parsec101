module UserParser (parser) where

import Text.Parsec

-- Keeps an ever-growing list alive: the heap cap stops it.
parser :: Parsec String () Integer
parser = return (let xs = [1 ..] :: [Integer] in sum xs + fromIntegral (length xs))
