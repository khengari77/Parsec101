module UserParser (parser) where

import Text.Parsec
import Data.Char (chr, digitToInt)
import Data.List (foldl')

data JSON
  = JNull
  | JBool Bool
  | JNumber Double
  | JString String
  | JArray [JSON]
  | JObject [(String, JSON)]
  deriving Show

type P = Parsec String ()

lexeme :: P a -> P a
lexeme p = p <* spaces

symbol :: Char -> P Char
symbol c = lexeme (char c)

keyword :: String -> P String
keyword s = lexeme (try (string s))

value :: P JSON
value = choice
  [ JNull <$ keyword "null"
  , JBool True <$ keyword "true"
  , JBool False <$ keyword "false"
  , JNumber <$> number
  , JString <$> stringLit
  , JArray <$> array
  , JObject <$> object
  ] <?> "value"

number :: P Double
number = lexeme (do
  sign <- option "" (string "-")
  int <- many1 digit
  frac <- option "" ((:) <$> char '.' <*> many1 digit)
  ex <- option "" expo
  return (read (sign ++ int ++ frac ++ ex))) <?> "number"
  where
    expo = do
      e <- oneOf "eE"
      s <- option "" (string "-" <|> ("" <$ char '+'))
      ds <- many1 digit
      return (e : s ++ ds)

stringLit :: P String
stringLit = lexeme (between (char '"') (char '"') (many strChar)) <?> "string"
  where
    strChar = noneOf "\"\\" <|> (char '\\' *> escape)
    escape = choice
      [ '"' <$ char '"', '\\' <$ char '\\', '/' <$ char '/'
      , '\b' <$ char 'b', '\f' <$ char 'f', '\n' <$ char 'n'
      , '\r' <$ char 'r', '\t' <$ char 't'
      , char 'u' *> (hex4 <$> count 4 hexDigit) ] <?> "escape"
    hex4 = chr . foldl' (\a c -> a * 16 + digitToInt c) 0

array :: P [JSON]
array = between (symbol '[') (symbol ']') (value `sepBy` symbol ',') <?> "array"

object :: P [(String, JSON)]
object = between (symbol '{') (symbol '}') (member `sepBy` symbol ',') <?> "object"
  where member = ((,) <$> (stringLit <* symbol ':') <*> value) <?> "member"

parser :: P JSON
parser = spaces *> value <* eof
