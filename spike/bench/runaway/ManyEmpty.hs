module UserParser (parser) where

import Text.Parsec

-- parsec itself raises an error for many on a parser that accepts "".
parser :: Parsec String () [Maybe Char]
parser = many (optionMaybe (char 'x'))
