#!/usr/bin/env bash
# Issues #1, #3, #6: build MicroHs for the browser.
#   stock  - exactly web-mhs/Makefile: base:canvhs, target emscripten_web
#   parsec - base:ghc-compat:transformers:mtl:parsec-traced, our own emcc flags (heap cap), REPL entry
#   driver - as parsec, but the entry point is hs/P101Driver.hs instead of the REPL
# Usage: scripts/build-web.sh DEPS_DIR OUT_DIR [stock|parsec|driver] [MAX_MEMORY]
# EXTRA_EMCC adds emcc flags to the parsec and driver builds.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
deps="${1:?deps dir}"; out="${2:?out dir}"; variant="${3:-parsec}"; maxmem="${4:-512MB}"
export PATH="$HOME/.mcabal/bin:$PATH"
if [ "$variant" != stock ]; then
  # The fork in ~/.mcabal must be the one in parsec-traced/ now.
  want="$("$here/scripts/install-fork.sh" --hash)"
  have="$(cat "$HOME/.mcabal/parsec-traced.sha" 2>/dev/null || echo none)"
  if [ "$want" != "$have" ]; then
    echo "parsec-traced/ has changed since it was installed into ~/.mcabal; run spike/scripts/install-fork.sh $deps" >&2
    exit 1
  fi
fi
source "$deps/emsdk/emsdk_env.sh" >/dev/null 2>&1
mkdir -p "$out/$variant"
cd "$deps/MicroHs/web-mhs"
case "$variant" in
  stock)
    mhs -temscripten_web -z -i -i../mhs -i../src MicroHs.Main \
      -o"$out/$variant/mhs-embed.js" --embed-packages base:canvhs ;;
  parsec|driver)
    # Same as the emscripten_web target in mhs.conf, plus:
    #  -sMAXIMUM_MEMORY   heap cap (the stock target only sets ALLOW_MEMORY_GROWTH)
    #  -sASYNCIFY_STACK_SIZE  1 MB instead of 4 KB for the stack saved when the runtime
    #                       yields (emscripten_sleep); with 4 KB the runtime aborted with
    #                       "unreachable" after 31 to 191 QuickCheck cases, with 1 MB not in 1,200
    #  -include emcc-compat.h  ghc-compat's System.Posix.Internals imports waitpid from
    #                       unistd.h; emscripten declares it in sys/wait.h, and embedding
    #                       a package compiles the FFI stubs of all its modules.
    compat="$here/web/emcc-compat.h"
    export CC=emcc MHSCONF=unix MHSCCLIBS="-lm"
    export MHSCCFLAGS="-O3 -sASYNCIFY -sEXPORTED_FUNCTIONS=['_main','_set_input_char'] -sEXPORTED_RUNTIME_METHODS=['FS','ccall'] -sFORCE_FILESYSTEM=1 -sALLOW_MEMORY_GROWTH -sMAXIMUM_MEMORY=$maxmem -sTOTAL_STACK=5MB -sASYNCIFY_STACK_SIZE=1048576 -DUSE_WEB_INPUT -Wno-address-of-packed-member -include $compat ${EXTRA_EMCC:-}"
    main=MicroHs.Main; [ "$variant" = driver ] && main=P101Driver
    mhs -tenvironment -z -i -i../mhs -i../src -i"$here/hs" "$main" \
      -o"$out/$variant/mhs-embed.js" --embed-packages base:ghc-compat:transformers:mtl:parsec-traced ;;
  *) echo "unknown variant $variant" >&2; exit 2 ;;
esac
cd "$out/$variant"
for f in mhs-embed.wasm mhs-embed.js; do
  raw=$(stat -c %s "$f"); gz=$(gzip -9c "$f" | wc -c); br=$(brotli -c -q 11 "$f" | wc -c)
  printf '%s %s raw=%d gzip=%d brotli=%d\n' "$variant" "$f" "$raw" "$gz" "$br"
done | tee sizes.txt
