module UserParser (parser) where

import Text.Parsec

-- Left recursion: expr calls itself before consuming anything.
expr :: Parsec String () Int
expr = (do { a <- expr; _ <- char '+'; b <- digitP; return (a + b) }) <|> digitP

digitP :: Parsec String () Int
digitP = (\c -> fromEnum c - fromEnum '0') <$> digit

parser :: Parsec String () Int
parser = expr
