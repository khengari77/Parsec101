module UserParser (parser) where

-- Golden case: what throws only once it is read, after some of it has been
-- made. "l" names a label whose text throws past its start, so its
-- example's trace is lost; "v" returns a value whose show throws past its
-- start, and its trace is kept; "m" throws an exception whose own text
-- throws. The harness reads all of an example before it writes any of it,
-- so each is an example of status exception and the others are as if
-- nothing threw.

import Text.Parsec

parser :: Parsec String () String
parser = do
    c <- anyChar <?> "char"
    case c of
        'l' -> (anyChar <?> ("label " ++ error "label")) >> return "l"
        'v' -> return ('v' : error "value")
        'm' -> error (error "message")
        _ -> return [c]
