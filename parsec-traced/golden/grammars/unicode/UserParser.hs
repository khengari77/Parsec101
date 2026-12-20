module UserParser (parser) where

-- Golden case: non-ASCII input and labels, written raw in the JSON (UTF-8).
-- Offsets count code points: an emoji is one, as is each Arabic letter.

import Text.Parsec

emoji :: Parsec String () Char
emoji = oneOf "😀😁🎉" <?> "وجه 😀"

arabic :: Parsec String () String
arabic = many1 (oneOf "ابتثجحخدذرزسشصضطظعغفقكلمنهوي") <?> "كلمة"

-- A label with a lone surrogate, which the JSON writes as U+FFFD. The
-- surrogate is made at run time: MicroHs turns "\xD800" in a string
-- literal into three characters (U+DCED U+DCA0 U+DC80), where GHC keeps
-- one.
bang :: Parsec String () Char
bang = char '!' <?> ("bang " ++ [toEnum 0xD800])

parser :: Parsec String () [Either Char String]
parser = many ((Left <$> (emoji <|> bang) <|> Right <$> arabic) <* spaces) <* (eof <?> "النهاية")
