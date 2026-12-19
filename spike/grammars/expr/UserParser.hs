-- Only for the Text.Parsec.Token (GenLanguageDef (LanguageDef)) import below:
-- GHC sees it as unused, MicroHs needs it (see the comment there).
{-# OPTIONS_GHC -Wno-unused-imports #-}
module UserParser (parser) where

import Text.Parsec
import Text.Parsec.Expr
import Data.Functor.Identity (Identity)
import Text.Parsec.Language (emptyDef)
import qualified Text.Parsec.Token as Tok
-- MicroHs b71de37 needs the constructor in scope unqualified for the
-- record update on langDef below (GHC does not); see docs/phase0-results.md.
import Text.Parsec.Token (GenLanguageDef (LanguageDef))

-- A small expression language: statements separated by semicolons,
-- let bindings, if/then/else, lambdas, function application,
-- arithmetic, comparisons and boolean operators.

data Expr
  = Num Integer
  | Dbl Double
  | Str String
  | BoolLit Bool
  | Var String
  | App Expr [Expr]
  | Lam [String] Expr
  | If Expr Expr Expr
  | Let String Expr Expr
  | Unary String Expr
  | Binary String Expr Expr
  | List [Expr]
  | Index Expr Expr
  deriving Show

data Stmt
  = Bind String [String] Expr
  | Eval Expr
  deriving Show

type P = Parsec String ()

langDef :: Tok.LanguageDef ()
langDef = emptyDef
  { Tok.commentStart    = "{-"
  , Tok.commentEnd      = "-}"
  , Tok.commentLine     = "--"
  , Tok.nestedComments  = True
  , Tok.identStart      = letter <|> char '_'
  , Tok.identLetter     = alphaNum <|> oneOf "_'"
  , Tok.opStart         = oneOf "+-*/^<>=!&|."
  , Tok.opLetter        = oneOf "+-*/^<>=!&|."
  , Tok.reservedNames   = ["let", "in", "if", "then", "else", "true", "false", "def"]
  , Tok.reservedOpNames = ["+", "-", "*", "/", "^", "==", "/=", "<", "<=", ">", ">=",
                           "&&", "||", "!", "\\", "->", "=", "++"]
  , Tok.caseSensitive   = True
  }

lexer :: Tok.TokenParser ()
lexer = Tok.makeTokenParser langDef

identifier :: P String
identifier = Tok.identifier lexer

reserved :: String -> P ()
reserved = Tok.reserved lexer

reservedOp :: String -> P ()
reservedOp = Tok.reservedOp lexer

parens, brackets :: P a -> P a
parens = Tok.parens lexer
brackets = Tok.brackets lexer

commaSep :: P a -> P [a]
commaSep = Tok.commaSep lexer

numberLit :: P Expr
numberLit = either Num Dbl <$> Tok.naturalOrFloat lexer <?> "number"

stringLit :: P Expr
stringLit = Str <$> Tok.stringLiteral lexer <?> "string"

boolLit :: P Expr
boolLit = (BoolLit True <$ reserved "true") <|> (BoolLit False <$ reserved "false")

table :: OperatorTable String () Identity Expr
table =
  [ [ prefix "-", prefix "!" ]
  , [ binary "^" AssocRight ]
  , [ binary "*" AssocLeft, binary "/" AssocLeft ]
  , [ binary "+" AssocLeft, binary "-" AssocLeft, binary "++" AssocRight ]
  , [ binary op AssocNone | op <- ["==", "/=", "<=", "<", ">=", ">"] ]
  , [ binary "&&" AssocRight ]
  , [ binary "||" AssocRight ]
  ]
  where
    binary name = Infix (Binary name <$ reservedOp name)
    prefix name = Prefix (Unary name <$ reservedOp name)

expr :: P Expr
expr = buildExpressionParser table application <?> "expression"

application :: P Expr
application = do
  f <- postfixed
  args <- many postfixed
  return (if null args then f else App f args)

postfixed :: P Expr
postfixed = do
  e <- atom
  idxs <- many (brackets expr)
  return (foldl Index e idxs)

atom :: P Expr
atom = choice
  [ numberLit
  , stringLit
  , boolLit
  , Var <$> identifier
  , List <$> brackets (commaSep expr)
  , lambda
  , ifExpr
  , letExpr
  , parens expr
  ] <?> "atom"

lambda :: P Expr
lambda = (do
  reservedOp "\\"
  ps <- many1 identifier
  reservedOp "->"
  Lam ps <$> expr) <?> "lambda"

ifExpr :: P Expr
ifExpr = (If <$> (reserved "if" *> expr) <*> (reserved "then" *> expr) <*> (reserved "else" *> expr)) <?> "if"

letExpr :: P Expr
letExpr = (do
  reserved "let"
  name <- identifier
  reservedOp "="
  rhs <- expr
  reserved "in"
  Let name rhs <$> expr) <?> "let"

stmt :: P Stmt
stmt = definition <|> (Eval <$> expr) <?> "statement"
  where
    definition = (do
      reserved "def"
      name <- identifier
      ps <- many identifier
      reservedOp "="
      Bind name ps <$> expr) <?> "definition"

parser :: P [Stmt]
parser = Tok.whiteSpace lexer *> stmt `sepEndBy` Tok.semi lexer <* eof
