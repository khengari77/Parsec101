'use strict';
// Reads a `_headers` file the way Cloudflare's static assets do
// (https://developers.cloudflare.com/workers/static-assets/headers/), so the
// checks (ci/check-asset-urls.cjs) and the smoke test's server
// (ui/e2e/smoke.cjs) see the headers the host will send:
//  - a rule is a path pattern line, then indented `Name: value` lines, or
//    `! Name` to drop a header set by a default or by an earlier rule;
//    # starts a comment
//  - `*` matches any characters (once per pattern), `:name` one path segment
//  - every rule that matches applies, in the byte order of their patterns;
//    within a rule the `!` lines go first
//  - a rule's header replaces the host's default (Cache-Control
//    "public, max-age=0, must-revalidate", Content-Type by extension), but a
//    header two rules both set is joined with ", " (so two Cache-Control
//    rules on one path would conflict)
//  - at most 100 rules, lines of at most 2,000 characters
const MAX_RULES = 100;
const MAX_LINE = 2000;
const DEFAULT_CACHE = 'public, max-age=0, must-revalidate';

/**
 * @typedef {{ pattern: string, re: RegExp, drop: string[], set: [string, string][] }} Rule
 */

/** The rules of a `_headers` file, or throws on a line it can't read. */
function parse(text) {
  /** @type {Rule[]} */
  const rules = [];
  text.split('\n').forEach((raw, i) => {
    const line = raw.replace(/\r$/, '');
    const where = `_headers:${i + 1}`;
    if (line.length > MAX_LINE) throw new Error(`${where}: longer than ${MAX_LINE} characters`);
    if (line.trim() === '' || line.trim().startsWith('#')) return;
    if (!/^\s/.test(line)) {
      if (!line.startsWith('/')) throw new Error(`${where}: a pattern must start with /: ${line}`);
      if ((line.match(/\*/g) || []).length > 1) throw new Error(`${where}: more than one * in ${line}`);
      const re = new RegExp(`^${line.replace(/[.+?^${}()|[\]\\]/g, '\\$&').replace(/\*/g, '.*').replace(/:[A-Za-z]\w*/g, '[^/]+')}$`);
      rules.push({ pattern: line, re, drop: [], set: [] });
      return;
    }
    const rule = rules[rules.length - 1];
    if (!rule) throw new Error(`${where}: a header before any pattern`);
    const body = line.trim();
    const drop = body.match(/^! (\S+)$/);
    const set = body.match(/^([A-Za-z0-9-]+):\s*(.*)$/);
    if (drop) rule.drop.push(drop[1].toLowerCase());
    else if (set) rule.set.push([set[1].toLowerCase(), set[2]]);
    else throw new Error(`${where}: not "Name: value" or "! Name": ${body}`);
  });
  if (rules.length > MAX_RULES) throw new Error(`_headers: ${rules.length} rules, over Cloudflare's ${MAX_RULES}`);
  return rules;
}

/** Byte order of two patterns, as Cloudflare sorts them. */
const byBytes = (a, b) => Buffer.compare(Buffer.from(a.pattern), Buffer.from(b.pattern));

/**
 * The headers (lower-case names) Cloudflare sends for `urlPath`, given the
 * rules and the Content-Type it would infer; and the rules that matched.
 * @param {Rule[]} rules @param {string} urlPath @param {string} contentType
 */
function headersFor(rules, urlPath, contentType) {
  /** @type {Map<string, {value: string, fromRule: boolean}>} */
  const out = new Map([['cache-control', { value: DEFAULT_CACHE, fromRule: false }], ['content-type', { value: contentType, fromRule: false }]]);
  const matched = [...rules].sort(byBytes).filter((r) => r.re.test(urlPath));
  for (const rule of matched) {
    for (const name of rule.drop) out.delete(name);
    for (const [name, value] of rule.set) {
      const had = out.get(name);
      out.set(name, had && had.fromRule ? { value: `${had.value}, ${value}`, fromRule: true } : { value, fromRule: true });
    }
  }
  return { headers: Object.fromEntries([...out].map(([k, v]) => [k, v.value])), matched: matched.map((r) => r.pattern) };
}

module.exports = { parse, headersFor, DEFAULT_CACHE };
