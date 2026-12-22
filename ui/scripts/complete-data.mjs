// Writes ui/js/complete-data.js, the names the grammar editor suggests
// (ui/js/complete.js): what each module a grammar may import exports, with
// each name's type and the first sentence of its Haddock comment.
//
// Usage: node ui/scripts/complete-data.mjs --microhs CLONE [--check]
//   CLONE: a MicroHs clone with the pinned MICROHS_COMMIT (spike/toolchain.env)
//   in it; its lib/ is read at that commit, whatever is checked out.
//   --check: write nothing, and fail when the committed file differs from
//   what the sources give (ci/check-complete-data.sh runs this).
//
// The modules are those runtime/worker/guard.js lets a grammar import
// (ALLOWED). Parsec's come from parsec-traced/src, the rest from MicroHs's
// lib/. Each module's exports are worked out from its export list and
// imports, as the compiler would but loosely: a name it can't find is
// reported and left out, never guessed. Operators and names that start with
// `_` are left out: the editor doesn't suggest them.
import fs from 'node:fs';
import path from 'node:path';
import process from 'node:process';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { tokenize, readHeader, localDefs, firstSentence } from '../js/hs-scan.js';

export const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
export const OUT = path.join(root, 'ui/js/complete-data.js');
const PARSEC_SRC = path.join(root, 'parsec-traced/src');

/** MICROHS_COMMIT from spike/toolchain.env. */
export function pinnedCommit() {
  const env = fs.readFileSync(path.join(root, 'spike/toolchain.env'), 'utf8');
  const m = /^MICROHS_COMMIT=([0-9a-f]{40})\b/m.exec(env);
  if (!m) throw new Error('no MICROHS_COMMIT in spike/toolchain.env');
  return m[1];
}

/** The modules a grammar may import, in guard.js's order. */
export function allowedModules() {
  const require = createRequire(import.meta.url);
  return [...require(path.join(root, 'runtime/worker/guard.js')).ALLOWED];
}

/** A Parsec module: one parsec-traced has, read from there. */
export const isParsec = (name) => name === 'Text.Parsec' || name.startsWith('Text.Parsec.')
  || name === 'Text.ParserCombinators.Parsec' || name.startsWith('Text.ParserCombinators.Parsec.');

/** Reads a module's source from parsec-traced/src, or null. */
export function readParsec(name) {
  if (!isParsec(name)) return null;
  const f = path.join(PARSEC_SRC, `${name.replace(/\./g, '/')}.hs`);
  return fs.existsSync(f) ? fs.readFileSync(f, 'utf8') : null;
}

/** A reader for MicroHs's lib/ at `commit` in the clone `clone`. */
export function microhsReader(clone, commit) {
  try {
    execFileSync('git', ['-C', clone, 'cat-file', '-e', `${commit}^{commit}`], { stdio: 'ignore' });
  } catch {
    throw new Error(`${clone} has no MicroHs commit ${commit} (spike/toolchain.env's MICROHS_COMMIT)`);
  }
  return (name) => {
    try {
      return execFileSync('git', ['-C', clone, 'show', `${commit}:lib/${name.replace(/\./g, '/')}.hs`], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], maxBuffer: 1 << 24 });
    } catch {
      return null;
    }
  };
}

const KIND = { value: 'v', constructor: 'c', type: 't', class: 'k' };
const isName = (n) => /^[\p{L}][\p{L}\p{N}_']*$/u.test(n) || /^_[\p{L}\p{N}_']+$/u.test(n);

/**
 * @typedef {{ id: string, name: string, kind: 'v' | 'c' | 't' | 'k', sig: string | null, doc: string, parent: string, origin: string }} Entity
 * @typedef {Map<string, Entity>} Names `v:x` (values and constructors) or `t:T` (types and classes) to the entity
 */

/**
 * The exports of `modules`, read with `read` (a module's name to its source,
 * or null when there is none).
 * @param {string[]} modules
 * @param {(name: string) => string | null} read
 * @returns {{ exports: Map<string, Entity[]>, warnings: string[] }}
 */
export function resolve(modules, read) {
  /** @type {string[]} */
  const warnings = [];
  /** @type {Map<string, { header: ReturnType<typeof readHeader>, local: Names } | null>} */
  const loaded = new Map();
  /** @type {Map<string, Names>} */
  let exported = new Map();
  /** @type {Map<string, Names>} the last pass's exports, for a module in an import cycle */
  let previous = new Map();
  let cycles = 0;
  const busy = new Set();

  const load = (name) => {
    if (loaded.has(name)) return loaded.get(name);
    const text = read(name);
    if (text == null) { loaded.set(name, null); return null; }
    const tokens = tokenize(text, { cpp: true });
    const header = readHeader(tokens);
    /** @type {Names} */
    const local = new Map();
    for (const d of localDefs(text, { tokens })) {
      const kind = /** @type {Entity['kind']} */ (KIND[d.kind]);
      const key = `${kind === 'v' || kind === 'c' ? 'v' : 't'}:${d.name}`;
      local.set(key, { id: `${name}.${key}`, name: d.name, kind, sig: d.sig, doc: firstSentence(d.doc), parent: d.parent || '', origin: name });
    }
    const m = { header, local };
    loaded.set(name, m);
    return m;
  };

  /** The entities with parent `t` that `t`'s own module defines. */
  const subsOf = (t) => {
    const m = load(t.origin);
    return m ? [...m.local.values()].filter((e) => e.parent === t.name) : [];
  };

  /** `names` cut down to an import list's items, or without them (hiding). */
  const select = (names, items, hiding) => {
    /** @type {Names} */
    const out = new Map();
    for (const it of items) {
      const keys = [];
      if (it.upper || it.ns === 'type') {
        keys.push(`t:${it.name}`);
        if (hiding || it.ns === 'pattern') keys.push(`v:${it.name}`);
      } else keys.push(`v:${it.name}`);
      const t = names.get(`t:${it.name}`);
      if (t && it.subs === true) for (const [k, e] of names) if (e.parent === t.name && e.origin === t.origin) keys.push(k);
      if (Array.isArray(it.subs)) for (const s of it.subs) keys.push(`v:${s}`);
      for (const k of keys) { const e = names.get(k); if (e) out.set(k, e); }
    }
    if (!hiding) return out;
    const rest = new Map(names);
    for (const k of out.keys()) rest.delete(k);
    return rest;
  };

  /** What module `name` has in scope: unqualified, and under each qualifier. */
  const scopeOf = (name, m) => {
    /** @type {Map<string, Entity[]>} */
    const unq = new Map();
    /** @type {Map<string, Map<string, Entity[]>>} */
    const qual = new Map();
    const put = (map, k, e) => {
      const list = map.get(k);
      if (!list) map.set(k, [e]);
      else if (!list.includes(e)) list.push(e);
    };
    for (const [k, e] of m.local) { put(unq, k, e); }
    const imports = [...m.header.imports];
    if (!m.header.noImplicitPrelude && name !== 'Prelude' && !imports.some((i) => i.module === 'Prelude')) {
      imports.push({ module: 'Prelude', qualified: false, as: null, hiding: false, items: null, start: 0, end: 0, listFrom: null, listClosed: false });
    }
    for (const imp of imports) {
      const all = exportsOf(imp.module);
      const names = imp.items ? select(all, imp.items, imp.hiding) : all;
      const alias = imp.as || imp.module;
      if (!qual.has(alias)) qual.set(alias, new Map());
      for (const [k, e] of names) {
        put(/** @type {Map<string, Entity[]>} */ (qual.get(alias)), k, e);
        if (!imp.qualified) put(unq, k, e);
      }
    }
    return { unq, qual };
  };

  /** @returns {Names} */
  function exportsOf(name) {
    const done = exported.get(name);
    if (done) return done;
    /** @type {Names} */
    const out = new Map();
    const m = load(name);
    if (!m) { exported.set(name, out); return out; }
    // An import cycle (MicroHs breaks them with {-# SOURCE #-} imports): the
    // module being worked out gives what it exported in the last pass.
    if (busy.has(name)) { cycles++; return previous.get(name) || out; }
    busy.add(name);
    if (!m.header.exports) {
      for (const [k, e] of m.local) out.set(k, e);
    } else {
      const { unq, qual } = scopeOf(name, m);
      const pick = (k, list) => {
        if (!list || !list.length) return null;
        return list.find((e) => e.origin === name) || list[0];
      };
      const lookup = (k) => {
        const dot = k.lastIndexOf('.');
        const bare = k.slice(0, 2) + k.slice(dot + 1);
        if (dot > 2 && /[A-Z]/.test(k[2])) {
          const q = qual.get(k.slice(2, dot));
          return pick(bare, q && q.get(bare));
        }
        return pick(k, unq.get(k));
      };
      for (const it of m.header.exports) {
        if (it.ns === 'module') {
          if (it.name === name) { for (const [k, e] of m.local) out.set(k, e); continue; }
          const q = qual.get(it.name);
          if (!q) { warnings.push(`${name}: exports module ${it.name}, which it doesn't import`); continue; }
          for (const [k, list] of q) for (const e of list) if ((unq.get(k) || []).includes(e)) out.set(k, e);
          continue;
        }
        const tk = `t:${it.name}`;
        const vk = `v:${it.name}`;
        const e = it.upper || it.ns === 'type' ? lookup(tk) || (it.ns === 'pattern' ? lookup(vk) : null) : lookup(vk);
        if (!e) { if (isName(it.name.slice(it.name.lastIndexOf('.') + 1))) warnings.push(`${name}: exports ${it.name}, not found`); continue; }
        out.set(`${e.kind === 'v' || e.kind === 'c' ? 'v' : 't'}:${e.name}`, e);
        if (it.subs === true) for (const s of subsOf(e)) out.set(`v:${s.name}`, s);
        else if (Array.isArray(it.subs)) {
          for (const s of it.subs) {
            const se = lookup(`v:${s}`) || subsOf(e).find((x) => x.name === s);
            if (se) out.set(`v:${se.name}`, se);
            else if (isName(s)) warnings.push(`${name}: exports ${it.name}(${s}), not found`);
          }
        }
      }
    }
    busy.delete(name);
    exported.set(name, out);
    return out;
  }

  // Passes until the exports stop changing: each module in a cycle starts
  // from what the last pass found.
  const sizes = () => [...exported.values()].reduce((n, x) => n + x.size, 0);
  let last = -1;
  for (let pass = 0; pass < 10; pass++) {
    warnings.length = 0;
    cycles = 0;
    for (const name of modules) exportsOf(name);
    const n = sizes();
    if (n === last || cycles === 0) break;
    last = n;
    previous = exported;
    exported = new Map();
  }
  for (const [name, m] of loaded) if (!m) warnings.push(`${name}: no source`);
  /** @type {Map<string, Entity[]>} */
  const exports = new Map();
  for (const name of modules) {
    const names = [...exportsOf(name).values()].filter((e) => isName(e.name) && !e.name.startsWith('_'));
    exports.set(name, names);
  }
  return { exports, warnings: [...new Set(warnings)] };
}

/**
 * The data file's object: entities shared between modules, each module's
 * exports as indices into them.
 * @param {Map<string, Entity[]>} exports
 * @param {string} commit
 */
export function tables(exports, commit) {
  /** @type {string[]} */
  const modules = [];
  const modIndex = (m) => { let i = modules.indexOf(m); if (i < 0) { i = modules.length; modules.push(m); } return i; };
  for (const m of exports.keys()) modIndex(m);
  /** @type {(string | number)[][]} */
  const entities = [];
  /** @type {Map<string, number>} */
  const index = new Map();
  /** @type {Record<string, number[]>} */
  const byModule = {};
  for (const [m, list] of exports) {
    byModule[m] = list.map((e) => {
      let i = index.get(e.id);
      if (i === undefined) {
        i = entities.length;
        index.set(e.id, i);
        entities.push([e.name, e.kind, e.sig || '', e.doc, e.parent, modIndex(e.origin)]);
      }
      return i;
    }).sort((a, b) => a - b);
  }
  return { microhs: commit, modules, entities, exports: byModule };
}

/** The data file's text. */
export function render(data) {
  return [
    '// Generated by ui/scripts/complete-data.mjs from parsec-traced/src and',
    `// MicroHs ${data.microhs} lib/: do not edit; run the script instead.`,
    '// The names ui/js/complete.js suggests: what each module a grammar may import exports.',
    'export default {',
    `  microhs: ${JSON.stringify(data.microhs)},`,
    `  modules: ${JSON.stringify(data.modules)},`,
    '  // [name, kind (v value, c constructor, t type, k class), type, first sentence of its doc,',
    '  //  the type or class it belongs to, the module that defines it (an index into modules)]',
    '  entities: [',
    ...data.entities.map((e) => `    ${JSON.stringify(e)},`),
    '  ],',
    '  // A module to the entities it exports.',
    '  exports: {',
    ...Object.entries(data.exports).map(([m, ix]) => `    ${JSON.stringify(m)}: ${JSON.stringify(ix)},`),
    '  },',
    '};',
    '',
  ].join('\n');
}

/** The data file's text from the sources, with MicroHs's lib/ read from `clone`. */
export function generate(clone) {
  const commit = pinnedCommit();
  const mhs = microhsReader(clone, commit);
  const read = (name) => (isParsec(name) ? readParsec(name) : mhs(name));
  const { exports, warnings } = resolve(allowedModules(), read);
  return { text: render(tables(exports, commit)), warnings };
}

function main(argv) {
  const at = argv.indexOf('--microhs');
  const clone = at >= 0 ? argv[at + 1] : process.env.MICROHS_CLONE;
  if (!clone) {
    console.error('usage: node ui/scripts/complete-data.mjs --microhs CLONE [--check] (or MICROHS_CLONE=CLONE)');
    return 2;
  }
  const { text, warnings } = generate(clone);
  for (const w of warnings) console.error(`note: ${w}`);
  if (argv.includes('--check')) {
    const old = fs.existsSync(OUT) ? fs.readFileSync(OUT, 'utf8') : '';
    if (old !== text) {
      console.error('::error file=ui/js/complete-data.js::out of date with its sources: run node ui/scripts/complete-data.mjs --microhs CLONE and commit it');
      return 1;
    }
    console.log('ui/js/complete-data.js matches parsec-traced/src and MicroHs lib/');
    return 0;
  }
  fs.writeFileSync(OUT, text);
  console.log(`wrote ui/js/complete-data.js (${text.length} bytes)`);
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = main(process.argv.slice(2));
}
