module UserParser (parser) where

-- Golden case: every kind of event, from the user's own choices. After a
-- '#', "ab" <|> "ac" commits on "#ac" (the left side fails after consuming
-- 'a'); try rewinds "xy" on "#xz"; "#xq" fails after consuming, as a label
-- and as a token string; "#?" fails with a message; "#" ends early. The
-- keywords use try and notFollowedBy, which rewind and commit inside.
-- Token events are on (the file `tokens`).

import Text.Parsec

keyword :: String -> Parsec String () String
keyword k = try (string k <* notFollowedBy alphaNum) <?> "keyword " ++ k

word :: Parsec String () String
word = (keyword "let" <|> keyword "in" <|> (many1 letter <?> "name")) <* spaces

ending :: Parsec String () String
ending = ((string "ab" <?> "ab") <|> (string "ac" <?> "ac"))
     <|> (try (string "xy" <?> "xy") <|> (string "xz" <?> "xz"))
     <|> (char '?' *> fail "no ? here")

parser :: Parsec String () [String]
parser = do
  ws <- many word <?> "words"
  end <- option "" (char '#' *> ending)
  eof
  return (ws ++ [end])
