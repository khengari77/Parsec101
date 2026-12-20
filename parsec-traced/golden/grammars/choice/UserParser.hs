module UserParser (parser) where

-- Golden case: every kind of event. <|> commits when its left side fails
-- after consuming; try rewinds; notFollowedBy does both; options and
-- failures, with and without consuming. Token events are on (the file
-- `tokens`).

import Text.Parsec

keyword :: String -> Parsec String () String
keyword k = try (string k <* notFollowedBy alphaNum) <?> "keyword " ++ k

word :: Parsec String () String
word = (keyword "let" <|> keyword "in" <|> (many1 letter <?> "name")) <* spaces

parser :: Parsec String () [String]
parser = do
  ws <- many word <?> "words"
  end <- (string "ab" <|> string "ac") <|> (try (string "xy") <|> string "xz") <|> option "" (string ".")
  eof
  return (ws ++ [end])
