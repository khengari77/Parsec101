// Bundles codemirror.js and CodeMirror 6 into dist/p101-codemirror.js, an ES
// module that wasm-bindgen imports (ui/src/bridge/codemirror.rs). Writes the
// file only when its content changes, so cargo and trunk's watcher don't
// rebuild for nothing. Trunk runs this before every build (Trunk.toml).
// Usage: node ui/js/build.mjs [--dev]   (--dev: not minified)
import { build } from 'esbuild';
import { readFile, writeFile, mkdir } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const out = join(here, 'dist', 'p101-codemirror.js');
const dev = process.argv.includes('--dev');

const result = await build({
  entryPoints: [join(here, 'codemirror.js')],
  bundle: true,
  format: 'esm',
  target: 'es2020',
  minify: !dev,
  legalComments: 'eof',
  write: false,
  logLevel: 'warning',
});
const text = result.outputFiles[0].text;
let old = null;
try { old = await readFile(out, 'utf8'); } catch { /* first build */ }
if (old !== text) {
  await mkdir(dirname(out), { recursive: true });
  await writeFile(out, text);
  console.log(`p101-codemirror.js: ${text.length} bytes written`);
}
