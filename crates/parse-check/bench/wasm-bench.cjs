// Times the wasm build of parse-check in Node (same V8 as Chrome).
//   crates/parse-check/build-wasm.sh
//   node crates/parse-check/bench/wasm-bench.cjs target/wasm32-unknown-unknown/release/parse_check.wasm spike/grammars/*/UserParser.hs
// For each file: the first (fresh) check, then the median of checks after a
// one-character edit in the middle, alternating with the original, which is
// what typing costs.
'use strict';
const fs = require('fs');
const { performance } = require('perf_hooks');

const [wasmPath, ...files] = process.argv.slice(2);
const t0 = performance.now();
const mod = new WebAssembly.Module(fs.readFileSync(wasmPath));
const t1 = performance.now();
const { exports: x } = new WebAssembly.Instance(mod, {});
const t2 = performance.now();
console.log(`compile ${(t1 - t0).toFixed(1)} ms, instantiate ${(t2 - t1).toFixed(1)} ms`);

function check(text) {
  const bytes = new TextEncoder().encode(text);
  const ptr = x.p101_alloc(bytes.length);
  new Uint8Array(x.memory.buffer, ptr, bytes.length).set(bytes);
  const r = x.p101_check(ptr, bytes.length);
  x.p101_free(ptr, bytes.length);
  return r === 0 ? 'clean' : 'errors';
}

const median = (xs) => xs.slice().sort((a, b) => a - b)[xs.length >> 1];
for (const f of files) {
  const src = fs.readFileSync(f, 'utf8');
  const a = performance.now();
  const first = check(src);
  const fresh = performance.now() - a;
  const mid = src.length >> 1;
  const edited = src.slice(0, mid) + ' ' + src.slice(mid);
  const times = [];
  for (let i = 0; i < 200; i++) {
    const s = performance.now();
    check(i % 2 ? src : edited);
    times.push(performance.now() - s);
  }
  console.log(`${f}: ${src.split('\n').length} lines, ${first}, first check ${fresh.toFixed(2)} ms, after a 1-char edit median ${median(times).toFixed(2)} ms, max ${Math.max(...times).toFixed(2)} ms`);
}
