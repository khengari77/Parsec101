module UserParser (parser) where

-- Golden case: examples that throw. "!" throws in the parse, so its trace
-- is lost too; "?" parses but its value throws in show, and its trace is
-- kept. The other examples are as if nothing threw. The text is what
-- `error` was given, which GHC and MicroHs report alike.

import Text.Parsec

parser :: Parsec String () Int
parser = do
    c <- anyChar <?> "char"
    if c == '!' then error "bang" else return (if c == '?' then error "lazy" else fromEnum c)
