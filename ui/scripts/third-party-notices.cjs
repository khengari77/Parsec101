// Writes THIRD_PARTY_NOTICES.txt: every third-party component the site ships,
// then the licence texts those components ship. Run by stage-build.sh.
//   Rust crates   every crate cargo builds into the ui wasm and the
//                 parse-check wasm (the ui, worker-client and parse-check
//                 crates' dependencies for wasm32, except dev-dependencies),
//                 from `cargo metadata`; texts from each crate's own licence
//                 files in ~/.cargo/registry
//   Haskell, C    MicroHs, the Hackage packages of spike/toolchain.env, and
//                 the parts of emscripten linked into the MicroHs build; texts
//                 copied into ui/notices/ from the pinned sources, named by the
//                 pin, so bumping a pin without copying the new text fails
//   parsec        parsec-traced/LICENSE
//   npm           the packages in the CodeMirror bundle (ui/js/package-lock.json,
//                 all but esbuild, which builds the bundle and isn't in it);
//                 texts from ui/js/node_modules
// Usage:
//   node ui/scripts/third-party-notices.cjs OUT          write OUT
//   node ui/scripts/third-party-notices.cjs --check FILE  exit 1 if FILE misses
//                                                       a component (ci/check-static-bundle.sh)
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const root = path.resolve(__dirname, '../..');
const notices = path.join(root, 'ui/notices');
// The crates whose dependencies make up the wasm modules: the app's, and
// build/parse-check.<hash>.wasm (tree-sitter and its Haskell grammar).
const ourCrates = new Set(['ui', 'worker-client', 'parse-check']);
const bundler = 'esbuild';
const licenceFile = /^(licen[cs]e|copying|copyright|notice|unlicense)([-._].*)?$/i;

/** @typedef {{ kind: string, name: string, version: string, licence: string, dir?: string, files?: string[], note?: string, by?: string }} Component */

/** The component's line in the list; --check looks for exactly this line. */
function line(/** @type {Component} */ c) {
  return `- ${c.kind} ${c.name} ${c.version} (${c.licence})`;
}

/** Top-level licence files of a package folder, sorted. */
function licenceFiles(/** @type {string} */ dir) {
  return fs.readdirSync(dir).filter((f) => licenceFile.test(f) && fs.statSync(path.join(dir, f)).isFile()).sort();
}

function rustCrates() {
  const out = execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', 'wasm32-unknown-unknown',
    '--manifest-path', path.join(root, 'Cargo.toml')], { encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 });
  const meta = JSON.parse(out);
  const pkgs = new Map(meta.packages.map((/** @type {any} */ p) => [p.id, p]));
  const nodes = new Map(meta.resolve.nodes.map((/** @type {any} */ n) => [n.id, n]));
  const members = new Set(meta.workspace_members);
  const seen = new Set();
  const todo = meta.packages.filter((/** @type {any} */ p) => members.has(p.id) && ourCrates.has(p.name)).map((/** @type {any} */ p) => p.id);
  if (todo.length !== ourCrates.size) throw new Error(`cargo metadata has no ${[...ourCrates].join(' or ')} crate`);
  while (todo.length) {
    const id = todo.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const d of nodes.get(id).deps) {
      // Normal and build dependencies: build scripts and proc macros only run
      // while building, but they are counted too, to be safe. Not dev ones.
      if (d.dep_kinds.some((/** @type {any} */ k) => k.kind !== 'dev')) todo.push(d.pkg);
    }
  }
  /** @type {Component[]} */
  const crates = [];
  for (const id of seen) {
    if (members.has(id)) continue; // our own crates
    const p = pkgs.get(id);
    const dir = path.dirname(p.manifest_path);
    const files = licenceFiles(dir);
    if (p.license_file && !files.includes(p.license_file)) files.push(p.license_file);
    const by = [p.authors.length ? `by ${p.authors.join(', ')}` : '', p.repository ?? ''].filter(Boolean).join(', ');
    crates.push({ kind: 'rust', name: p.name, version: p.version, licence: p.license || `see ${p.license_file}`, dir, files, by });
  }
  return crates;
}

/** KEY=value pairs of spike/toolchain.env. */
function toolchain() {
  /** @type {Record<string, string>} */
  const env = {};
  for (const l of fs.readFileSync(path.join(root, 'spike/toolchain.env'), 'utf8').split('\n')) {
    const m = /^([A-Z0-9_]+)=("([^"]*)"|\S*)/.exec(l);
    if (m) env[m[1]] = m[3] ?? m[2];
  }
  return env;
}

function haskellAndC() {
  const env = toolchain();
  const em = env.EMSDK_VERSION;
  /** @type {Component[]} */
  const list = [
    { kind: 'haskell', name: 'MicroHs', version: env.MICROHS_COMMIT, licence: 'Apache-2.0', files: [`MicroHs-${env.MICROHS_COMMIT}.txt`],
      note: 'the compiler and its runtime, in build/mhs-embed.wasm and build/mhs-embed.js; its notice refers to the Apache License 2.0, whose full text is under "Apache-2.0" below' },
    { kind: 'c', name: 'emscripten', version: em, licence: 'MIT OR NCSA', files: [`emscripten-${em}.txt`], note: 'the JavaScript glue in build/mhs-embed.js and its system libraries' },
    { kind: 'c', name: 'musl', version: `emscripten-${em}`, licence: 'MIT', files: [`musl-emscripten-${em}.txt`], note: "emscripten's C library, in build/mhs-embed.wasm" },
    { kind: 'c', name: 'compiler-rt', version: `emscripten-${em}`, licence: 'Apache-2.0 WITH LLVM-exception', files: [`compiler-rt-emscripten-${em}.txt`], note: "emscripten's compiler runtime, in build/mhs-embed.wasm" },
  ];
  const licences = { 'ghc-compat': 'Apache-2.0', transformers: 'BSD-3-Clause', mtl: 'BSD-3-Clause' };
  for (const pv of env.HACKAGE_PKGS.split(/\s+/).filter(Boolean)) {
    const [, name, version] = /^(.*)-([0-9.]+)$/.exec(pv) ?? [];
    if (!(name in licences)) throw new Error(`no licence known for the Hackage package ${pv}: add it to third-party-notices.cjs and its text to ui/notices/`);
    list.push({ kind: 'haskell', name, version, licence: licences[/** @type {keyof typeof licences} */ (name)], files: [`${pv}.txt`] });
  }
  for (const c of list) c.dir = notices;
  const cabal = fs.readFileSync(path.join(root, 'parsec-traced/parsec.cabal'), 'utf8');
  const version = (/^version:\s*(\S+)/m.exec(cabal) ?? [])[1];
  list.push({ kind: 'haskell', name: 'parsec', version, licence: 'BSD-2-Clause', dir: path.join(root, 'parsec-traced'), files: ['LICENSE'],
    note: "as parsec-traced, parsec with Parsec101's changes" });
  return list;
}

function npmPackages() {
  const js = path.join(root, 'ui/js');
  const lock = JSON.parse(fs.readFileSync(path.join(js, 'package-lock.json'), 'utf8')).packages;
  /** Where node would find dep from the package at key (lockfile v3 keys are paths). */
  function find(/** @type {string} */ key, /** @type {string} */ dep) {
    for (let at = key; ; at = at.replace(/\/?node_modules\/(@[^/]+\/)?[^/]+$/, '')) {
      const k = `${at ? `${at}/` : ''}node_modules/${dep}`;
      if (lock[k]) return k;
      if (!at) throw new Error(`ui/js/package-lock.json: ${key || 'the root'} needs ${dep}, which isn't there`);
    }
  }
  const seen = new Set();
  const todo = Object.keys(lock[''].dependencies).filter((d) => d !== bundler).map((d) => find('', d));
  while (todo.length) {
    const k = todo.pop();
    if (k === undefined || seen.has(k)) continue;
    seen.add(k);
    for (const d of Object.keys(lock[k].dependencies ?? {})) todo.push(find(k, d));
  }
  return [...seen].map((k) => ({ kind: 'npm', name: k.replace(/^.*node_modules\//, ''), version: lock[k].version, licence: lock[k].license ?? 'unknown', dir: path.join(js, k) }));
}

/** @returns {Component[]} */
function components() {
  const all = [...rustCrates(), ...haskellAndC(), ...npmPackages()];
  const order = ['haskell', 'c', 'rust', 'npm'];
  return all.sort((a, b) => order.indexOf(a.kind) - order.indexOf(b.kind) || a.name.localeCompare(b.name, 'en') || a.version.localeCompare(b.version, 'en'));
}

function write(/** @type {string} */ outFile) {
  const list = components();
  // Each distinct text once, with every component that ships it.
  /** @type {Map<string, string[]>} */
  const texts = new Map();
  const add = (/** @type {string} */ text, /** @type {string} */ who) => {
    const key = text.replace(/[ \t]+$/gm, '').replace(/\s+$/, '');
    texts.set(key, [...(texts.get(key) ?? []), who]);
  };
  const without = [];
  for (const c of list) {
    if (c.kind === 'npm') c.files = licenceFiles(/** @type {string} */ (c.dir));
    if (!c.files?.length) { without.push(c); continue; }
    for (const f of c.files) add(fs.readFileSync(path.join(/** @type {string} */ (c.dir), f), 'utf8'), `${c.name} ${c.version} (${f})`);
  }
  add(fs.readFileSync(path.join(root, 'LICENSE-APACHE'), 'utf8'), 'Apache-2.0: the Apache License 2.0, which MicroHs refers to');
  const rule = '='.repeat(78);
  const out = [
    'Third-party notices for Parsec101',
    '',
    "Parsec101's own code is licensed MIT OR Apache-2.0 (LICENSE-MIT and",
    'LICENSE-APACHE in its repository). This site also contains the components',
    'listed here. Their licence texts follow the list, as each component ships',
    'them; a text shipped word for word by several components is printed once,',
    'under all their names. This file is generated by',
    'ui/scripts/third-party-notices.cjs when the site is built.',
    '',
    `Components (${list.length})`,
    '',
    ...list.map((c) => line(c) + (c.note ? `\n    ${c.note}` : '')),
    '',
  ];
  if (without.length) {
    out.push('These components ship no licence file of their own; their declared licence is', 'in the list, and their authors and source are:', '');
    for (const c of without) out.push(`- ${c.kind} ${c.name} ${c.version}${c.by ? `: ${c.by}` : ''}`);
    out.push('');
  }
  for (const [text, who] of texts) out.push(rule, ...who, rule, '', text, '');
  fs.writeFileSync(outFile, out.join('\n'));
  console.log(`third-party-notices: ${list.length} components, ${texts.size} licence texts in ${outFile}`);
}

function check(/** @type {string} */ file) {
  if (!fs.existsSync(file)) { console.log(`::error::${file} is missing`); process.exit(1); }
  const have = new Set(fs.readFileSync(file, 'utf8').split('\n'));
  const list = components();
  const missing = list.filter((c) => !have.has(line(c)));
  for (const c of missing) console.log(`::error::${file} does not list ${line(c).slice(2)}`);
  if (missing.length) process.exit(1);
  console.log(`third-party notices ${file}: all ${list.length} components listed`);
}

const args = process.argv.slice(2);
if (args[0] === '--check' && args[1]) check(args[1]);
else if (args.length === 1 && !args[0].startsWith('-')) write(args[0]);
else { console.error('usage: third-party-notices.cjs OUT | --check FILE'); process.exit(2); }
