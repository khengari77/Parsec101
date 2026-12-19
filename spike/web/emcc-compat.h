/* Force-included into the web build (scripts/build-web.sh).
   ghc-compat's System.Posix.Internals imports waitpid from "unistd.h";
   emscripten declares it in <sys/wait.h>. Skipped for the .S file. */
#ifndef __ASSEMBLER__
#include <sys/wait.h>
#endif
