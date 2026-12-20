module UserParser (parser) where

import Text.Parsec

data Date = Date Int Int Int
  deriving Show

number :: Int -> String -> Parsec String () Int
number n name = read <$> count n digit <?> name

date :: Parsec String () Date
date = (do
  y <- number 4 "year"
  _ <- char '-'
  m <- number 2 "month"
  _ <- char '-'
  d <- number 2 "day"
  return (Date y m d)) <?> "date"

parser :: Parsec String () [Date]
parser = spaces *> many (date <* spaces) <* eof
