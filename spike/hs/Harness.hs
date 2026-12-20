module Harness (main) where

-- The playground's harness: runs the user's `parser` on every example in
-- ex/ and prints the trace, version 1 of the contract in
-- docs/build-plan.md, between markers (Text.Parsec.Trace.Run).

import Text.Parsec.Trace.Run (runExamples)
import UserParser (parser)

main :: IO ()
main = runExamples parser
