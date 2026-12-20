module UserParser (parser) where

-- Golden case: non-ASCII input and labels, written raw in the JSON (UTF-8).
-- Offsets count code points: an emoji is one, as is each Arabic letter.

import Text.Parsec

emoji :: Parsec String () Char
emoji = oneOf "😀😁🎉" <?> "وجه 😀"

arabic :: Parsec String () String
arabic = many1 (oneOf "ابتثجحخدذرزسشصضطظعغفقكلمنهوي") <?> "كلمة"

parser :: Parsec String () [Either Char String]
parser = many ((Left <$> emoji <|> Right <$> arabic) <* spaces) <* (eof <?> "النهاية")
