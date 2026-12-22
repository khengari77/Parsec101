module EmitBench where

-- The e_<way>, w_<way> and enc_<encoder> names are the ways listed below, as
-- spike/bench/emit-cost.cjs calls them.
{- HLINT ignore "Use camelCase" -}

-- The ways the harness could write its result, for spike/bench/emit-cost.cjs,
-- which loads this module into the REPL of a web build next to UserParser.hs
-- and the ex/ files of a run. Each e_<way> writes the same document as
-- Text.Parsec.Trace.Run.runExamples, built and written one example at a time
-- as runExamples does; w_<way> builds the whole document first and times the
-- writing alone; enc_<encoder> times turning the built document into UTF-8
-- bytes. A time goes to bench/t, in microseconds.
--
--   a     putStr of the String, today's way (MicroHs writes it a character
--         at a time, taking the handle's lock for each)
--   b     augustss/MicroHs#635's hPutStr: chunks of 512 characters, each
--         evaluated and then written with putb, the handle's lock taken
--         once a chunk. Copied without the lock (System.IO.Internal is
--         hidden from other packages), so it costs a little less than #635
--   c     UTF-8 bytes, Data.ByteString.hPut stdout. Wrong past ASCII:
--         stdout encodes each byte again as a character (bfile.c, the utf8
--         transducer has no writeb)
--   cbin  UTF-8 bytes, Data.ByteString.hPut on /dev/stdout opened binary
--   d     UTF-8 bytes, Data.ByteString.hPut to a MEMFS file the host reads,
--         and a short line on stdout to say it is there
--   e     UTF-8 bytes, write(2) on fd 1 (ghc-compat's c_write)
--   e2    UTF-8 bytes, hPutBuf stdout. Wrong past ASCII, as c

import Control.Exception (evaluate, onException)
import Control.Monad (void, when, zipWithM_)
import qualified Data.ByteString as BS
import Data.ByteString.Internal (packUTF8)
import Data.Char (isSpace, ord)
import Data.IORef
import qualified Data.Text as T
import Data.Text.Encoding (encodeUtf8)
import Data.Word (Word8)
import Foreign.C.Types (CInt)
import Foreign.ForeignPtr (ForeignPtr, withForeignPtr)
import Foreign.Ptr (Ptr, castPtr, plusPtr)
import System.IO
import System.IO.TimeMilli (getTimeMicro)
import System.Posix.Internals (c_write)

import Unsafe.Coerce (unsafeCoerce)

import Text.Parsec.Trace (TraceOptions(..), defaultTraceOptions)
import Text.Parsec.Trace.Run (RunOptions(..), defaultRunOptions, runExample)
import UserParser (parser)

data BFILE

foreign import ccall unsafe "putb" c_putb :: Int -> Ptr BFILE -> IO ()

-- System.IO_Handle's Handle, constructor for constructor, to reach the
-- BFILE behind stdout.
data Handle' = Handle' (ForeignPtr BFILE) () [Char] | StdHandle' Int (ForeignPtr BFILE) () [Char]

withBFILE :: Handle -> (Ptr BFILE -> IO a) -> IO a
withBFILE h io = case unsafeCoerce h of
  Handle' fp _ _ -> withForeignPtr fp io
  StdHandle' _ fp _ _ -> withForeignPtr fp io

-- The document, piece by piece as runExamples writes it, the newline last.
stream :: (String -> IO ()) -> IO ()
stream out = do
  n <- num "n" 0
  inputs <- mapM (rd . show) [0 .. n - 1]
  limit <- num "limit" 200
  cap <- num "cap" (traceCap defaultTraceOptions)
  tokens <- num "tokens" 0
  nonce <- filter (not . isSpace) <$> rd "nonce"
  let o = defaultRunOptions
            { runLimit = if limit <= 0 then Nothing else Just limit
            , runTrace = defaultTraceOptions { traceCap = cap, traceTokens = tokens /= 0 } }
  out ("@@BEGIN" ++ nonce ++ "@@{\"version\":1,\"phase\":\"run\",\"examples\":[")
  zipWithM_ (\sep i -> out sep >> runExample o parser i >>= out) ("" : repeat ",") inputs
  out ("]}@@END" ++ nonce ++ "@@\n")
  where
    rd f = do s <- readFile ("ex/" ++ f); _ <- evaluate (length s); return s
    num f d = do
      s <- rd f
      return (if all isSpace s then d else read s)

-- #635's hPutStr, but for the lock, stderr's case and the surrogate check
-- (the JSON has no surrogates).
hPutStrB :: Handle -> String -> IO ()
hPutStrB _ [] = return ()
hPutStrB h cs = do
  let (ds, es) = splitLine 512 cs
  seq (foldr seq () ds) (return ()) `onException` mapM_ (hPutChar h) ds
  withBFILE h $ \ p -> mapM_ (\ c -> c_putb (ord c) p) ds
  hPutStrB h es

splitLine :: Int -> String -> (String, String)
splitLine _ [] = ([], [])
splitLine n (c:cs)
  | n <= 1 || c == '\n' = ([c], cs)
  | otherwise = let (ds, es) = splitLine (n - 1) cs in (c:ds, es)

writeFd1 :: BS.ByteString -> IO ()
writeFd1 bs = BS.useAsCStringLen bs $ \ (p, len) -> go (castPtr p) len
  where
    go :: Ptr Word8 -> Int -> IO ()
    go p len = when (len > 0) $ do
      k <- fromIntegral <$> c_write (1 :: CInt) p (fromIntegral len)
      when (k <= 0) $ ioError (userError "write: nothing written")
      go (p `plusPtr` k) (len - k)

timed :: IO () -> IO ()
timed io = do
  t0 <- getTimeMicro
  io
  t1 <- getTimeMicro
  writeFile "bench/t" (show (t1 - t0))

-- Ends with the line runtime.js would wait for, so a host reading the file
-- knows it is whole.
fileDone :: IO ()
fileDone = putStrLn "@@FILE@@" >> hFlush stdout

utf8 :: String -> BS.ByteString
utf8 = packUTF8

-- End to end: built and written one example at a time.
e_a, e_b, e_c, e_cbin, e_d, e_e, e_e2 :: IO ()
e_a = stream putStr >> hFlush stdout
e_b = stream (hPutStrB stdout) >> hFlush stdout
e_c = stream (BS.hPut stdout . utf8) >> hFlush stdout
e_cbin = do
  hFlush stdout
  h <- openBinaryFile "/dev/stdout" WriteMode
  stream (BS.hPut h . utf8)
  hClose h
e_d = do
  h <- openBinaryFile "bench/out" WriteMode
  stream (BS.hPut h . utf8)
  hClose h
  fileDone
e_e = hFlush stdout >> stream (writeFd1 . utf8)
e_e2 = stream (\ s -> let b = utf8 s in BS.useAsCStringLen b (uncurry (hPutBuf stdout))) >> hFlush stdout

-- The document, built whole and forced.
built :: IO [String]
built = do
  r <- newIORef []
  stream (\ s -> evaluate (length s) >> modifyIORef r (s :))
  reverse <$> readIORef r

builtBytes :: IO [BS.ByteString]
builtBytes = built >>= mapM (\ s -> let b = utf8 s in evaluate (BS.length b) >> return b)

-- The writing alone.
w_a, w_b, w_c, w_cbin, w_d, w_e, w_e2 :: IO ()
w_a = built >>= \ ps -> timed (mapM_ putStr ps >> hFlush stdout)
w_b = built >>= \ ps -> timed (mapM_ (hPutStrB stdout) ps >> hFlush stdout)
w_c = builtBytes >>= \ bs -> timed (mapM_ (BS.hPut stdout) bs >> hFlush stdout)
w_cbin = builtBytes >>= \ bs -> timed $ do
  hFlush stdout
  h <- openBinaryFile "/dev/stdout" WriteMode
  mapM_ (BS.hPut h) bs
  hClose h
w_d = builtBytes >>= \ bs -> timed $ do
  h <- openBinaryFile "bench/out" WriteMode
  mapM_ (BS.hPut h) bs
  hClose h
  fileDone
w_e = builtBytes >>= \ bs -> timed (hFlush stdout >> mapM_ writeFd1 bs)
w_e2 = builtBytes >>= \ bs -> timed (mapM_ (\ b -> BS.useAsCStringLen b (uncurry (hPutBuf stdout))) bs >> hFlush stdout)

-- The encoding alone, of the whole document in one piece.
encWith :: (String -> BS.ByteString) -> IO ()
encWith f = do
  s <- concat <$> built
  _ <- evaluate (length s)
  timed (void (evaluate (BS.length (f s))))

enc_packUTF8, enc_text, enc_hand :: IO ()
enc_packUTF8 = encWith packUTF8
enc_text = encWith (encodeUtf8 . T.pack)
enc_hand = encWith (BS.pack . concatMap hand)

-- UTF-8 by hand, as Haskell code.
hand :: Char -> [Word8]
hand ch
  | c < 0x80 = [fromIntegral c]
  | c < 0x800 = [fromIntegral (0xc0 + c `div` 64), cont c]
  | c < 0x10000 = [fromIntegral (0xe0 + c `div` 4096), cont (c `div` 64), cont c]
  | otherwise = [fromIntegral (0xf0 + c `div` 262144), cont (c `div` 4096), cont (c `div` 64), cont c]
  where
    c = ord ch
    cont x = fromIntegral (0x80 + x `mod` 64)
