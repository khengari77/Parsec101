{-# LANGUAGE FlexibleContexts #-}
-- | Styles users are likely to paste: applicative and monadic parsec,
-- operators, records, guards, comments with (unbalanced brackets, strings
-- with ( and ), char literals, Arabic and emoji text.
module UserParser (parser, Token(..)) where

import Text.Parsec
import Text.Parsec.String (Parser)
import qualified Text.Parsec.Token as Tok
import Text.Parsec.Language (emptyDef, LanguageDef)
import Data.Char (isDigit, isSpace)
import Data.List (foldl')
import Control.Monad (void, when)

{- A block comment {- nested -} with ] and ) in it. -}

data Token
  = TNum Integer
  | TName String
  | TOp Char
  deriving (Show, Eq)

newtype Wrapped a = Wrapped { unwrap :: a } deriving Show

data Config = Config { cfgName :: String, cfgDepth :: !Int }

infixl 6 <+>
(<+>) :: Parser a -> Parser b -> Parser (a, b)
p <+> q = (,) <$> p <*> q

parser :: Parser [Token]
parser = spaces *> many (token' <* spaces) <* eof

token' :: Parser Token
token' = number <|> name <|> op <?> "token"
  where
    number = TNum . read <$> many1 digit
    name = TName <$> ((:) <$> letter <*> many alphaNum)
    op = TOp <$> oneOf "+-*/()[]"

-- Monadic style with guards, let and case.
signed :: Parser Integer
signed = do
  sign <- optionMaybe (char '-' <|> char '+')
  ds <- many1 digit
  let n = foldl' (\acc d -> acc * 10 + toInteger (fromEnum d - fromEnum '0')) 0 ds
  case sign of
    Just '-' -> return (negate n)
    _ | n > 1000000 -> fail "too big"
      | otherwise -> pure n

quoted :: Parser String
quoted = between (char '"') (char '"') (many (noneOf "\"\\" <|> escaped))
  where
    escaped = char '\\' >> choice
      [ '\n' <$ char 'n'
      , '\'' <$ char '\''
      , '"' <$ char '"'
      ]

arabic :: Parser String
arabic = string "مرحبا" <|> string "🙂 ok" <|> string "(not a paren)"

lexer :: Tok.TokenParser ()
lexer = Tok.makeTokenParser emptyDef { Tok.commentLine = "--", Tok.reservedNames = ["let", "in"] }

listOf :: Parser a -> Parser [a]
listOf p = brackets' (p `sepBy` (char ',' >> spaces))
  where brackets' = between (char '[' >> spaces) (spaces >> char ']')

expr :: Parser Integer
expr = term `chainl1` addop
  where
    term = factor `chainl1` mulop
    factor = signed <|> between (char '(') (char ')') expr
    addop = (+) <$ char '+' <|> (-) <$ char '-'
    mulop = (*) <$ char '*'

skipLine :: Parser ()
skipLine = void (manyTill anyChar (try (void newline) <|> eof))

evens :: [Int]
evens = [x * 2 | x <- [0 .. 10], even x, let y = x, y >= 0]

describe :: Int -> String
describe n
  | n < 0 = "negative"
  | n == 0 = if True then "zero" else "?"
  | otherwise = let s = show n in s ++ "!"

hex :: Integer
hex = 0xFF + 0o17 + 1_000

class Pretty a where
  pretty :: a -> String

instance Pretty Token where
  pretty (TNum n) = show n
  pretty (TName s) = s
  pretty (TOp c) = [c]

main :: IO ()
main = do
  let input = "1 + 2 * (3 - 4)"
  when (not (null input)) $
    print (parse (expr <* eof) "<input>" (filter (not . isSpace) input))
  mapM_ print [isDigit c | c <- input]
