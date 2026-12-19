// Prints the size of FILE after brotli at quality 11 with a 16 MB window, the
// same settings as `brotli -q 11` (so no brotli binary is needed in CI).
// Usage: node ci/brotli-size.cjs FILE
'use strict';
const fs = require('fs');
const zlib = require('zlib');
const data = fs.readFileSync(process.argv[2]);
const out = zlib.brotliCompressSync(data, {
  params: {
    [zlib.constants.BROTLI_PARAM_QUALITY]: 11,
    [zlib.constants.BROTLI_PARAM_LGWIN]: 24,
    [zlib.constants.BROTLI_PARAM_SIZE_HINT]: data.length,
  },
});
console.log(out.length);
