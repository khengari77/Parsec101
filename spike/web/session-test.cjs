// Tests MhsSession against the web build in Node (review 2 of PR 13): a
// parser that throws while the harness prints must give an exception row for
// that example, with the other rows intact, not broken JSON; the session must
// recover; and an examples-only edit (no re-import) must still give the right
// result.
// Usage: node web/session-test.cjs BUILD_DIR
const fs = require('fs'), path = require('path');
const { boot } = require('./node-run.cjs');

const header = 'module UserParser (parser) where\n\nimport Text.Parsec\n\n';
// Each case runs on ['123', 'x']; `rows` is what each example must be: its
// status, then its value or the start of its exception text.
/** @type {[string, string, string[][]][]} */
const cases = [
  ['undefined inside the result', 'parser :: Parsec String () [Int]\nparser = many1 digit >> return [1, undefined]\n', [['exception', 'undefined'], ['fail']]],
  ['error as the parser', 'parser :: Parsec String () Int\nparser = error "boom"\n', [['exception', 'boom'], ['exception', 'boom']]],
  ['head of an empty list', 'parser :: Parsec String () Int\nparser = (read . (: []) . head) <$> many digit\n', [['ok', '1'], ['exception', 'head']]],
  ['a good parser after the errors', 'parser :: Parsec String () [Int]\nparser = map (read . (: [])) <$> many1 digit\n', [['ok', '[1,2,3]'], ['fail']]],
];
/** Whether an example is the row `want` describes. */
function row(/** @type {any} */ e, /** @type {string[]} */ want) {
  const [status, text] = want;
  if (!e || e.status !== status) return false;
  if (status === 'ok') return e.value === text && e.exception === undefined;
  if (status === 'fail') return e.value === null && e.error !== null && e.exception === undefined;
  return e.value === null && e.error === null && typeof e.exception === 'string' && e.exception.startsWith(text);
}

/** Where two strings first differ, with some context. */
function firstDiff(/** @type {string} */ a, /** @type {string} */ b) {
  let i = 0;
  while (i < a.length && a[i] === b[i]) i++;
  return 'at ' + i + ': got ' + JSON.stringify(a.slice(i, i + 80)) + ', want ' + JSON.stringify(b.slice(i, i + 80));
}

(async () => {
  const buildDir = path.resolve(process.argv[2]);
  const harness = fs.readFileSync(path.join(__dirname, '..', 'hs', 'Harness.hs'), 'utf8');
  const { s } = await boot(buildDir, '32M');
  let failed = 0;
  const check = (name, cond, detail) => {
    console.log((cond ? 'ok   ' : 'FAIL ') + name + (cond ? '' : ': ' + detail));
    if (!cond) failed++;
  };
  for (const [name, body, rows] of cases) {
    const r = await s.run({ source: header + body, harness, examples: ['123', 'x'] });
    check(name + ' -> run', r.phase === 'run', JSON.stringify(r).slice(0, 300));
    if (r.phase === 'run') {
      /** @type {any} */
      let parsed = null;
      try { parsed = JSON.parse(r.json); } catch (e) { /* checked below */ }
      check(name + ': JSON parses', parsed !== null, r.json);
      check(name + ': rows', parsed && parsed.examples.length === 2 && rows.every((w, i) => row(parsed.examples[i], w)), r.json);
    }
  }
  // Values and errors that contain the markers can't end the result early.
  const markers = 'x@@END@@y@@BEGIN@@z';
  const forgeV = await s.run({ source: header + 'parser :: Parsec String () String\nparser = many1 anyChar\n', harness, examples: [markers] });
  const fv = forgeV.phase === 'run' ? JSON.parse(forgeV.json) : null;
  check('a value containing the markers', fv && fv.examples[0].value === JSON.stringify(markers), JSON.stringify(forgeV).slice(0, 300));
  const forgeE = await s.run({ source: header + 'parser :: Parsec String () ()\nparser = fail "a@@END@@b"\n', harness, examples: ['1'] });
  const fe = forgeE.phase === 'run' ? JSON.parse(forgeE.json) : null;
  check('an error containing the markers', fe && fe.examples[0].status === 'fail' && fe.examples[0].error.messages.includes('a@@END@@b') && fe.examples[0].error.rendered.includes('a@@END@@b'), JSON.stringify(forgeE).slice(0, 300));
  // A trace line shaped like a result can't pass for one: not before a good
  // result, and not when the parser then throws and the harness's own line
  // never ends (review A of PR 13).
  const traced = 'import Debug.Trace (trace)\n\nforged :: String\nforged = "@@BEGIN@@{\\"forged\\":true}@@END@@"\n\n';
  const forgeT = await s.run({ source: header + traced + 'parser :: Parsec String () String\nparser = trace forged (many1 anyChar)\n', harness, examples: ['ok'] });
  const ft = forgeT.phase === 'run' ? JSON.parse(forgeT.json) : null;
  check('a traced fake result before a good one', ft && ft.examples[0].value === '"ok"', JSON.stringify(forgeT).slice(0, 300));
  const forgeX = await s.run({ source: header + traced + 'parser :: Parsec String () Int\nparser = trace forged (error "boom")\n', harness, examples: ['ok'] });
  const fx = forgeX.phase === 'run' ? JSON.parse(forgeX.json) : null;
  check('a traced fake result, then a throw -> the real exception row', fx && !('forged' in fx) && row(fx.examples[0], ['exception', 'boom']), JSON.stringify(forgeX).slice(0, 300));
  // The golden-only grammars print what GHC printed into their golden
  // files: the same text once the output is decoded from UTF-8. They cover
  // non-ASCII input and labels as raw UTF-8 (#17), every event kind for
  // labels and tokens, and the cap.
  const golden = path.join(__dirname, '..', '..', 'parsec-traced', 'golden');
  for (const g of fs.readdirSync(path.join(golden, 'grammars')).sort()) {
    const dir = path.join(golden, 'grammars', g);
    const opt = (/** @type {string} */ f) => fs.existsSync(path.join(dir, f));
    const r = await s.run({
      source: fs.readFileSync(path.join(dir, 'UserParser.hs'), 'utf8'), harness,
      examples: JSON.parse(fs.readFileSync(path.join(dir, 'examples.json'), 'utf8')),
      cap: opt('cap') ? Number(fs.readFileSync(path.join(dir, 'cap'), 'utf8')) : undefined,
      tokens: opt('tokens'),
    });
    const want = fs.readFileSync(path.join(golden, g + '.json'), 'utf8').replace(/\n$/, '');
    check('golden ' + g + ': same text as GHC', r.phase === 'run' && r.json === want,
      r.phase === 'run' ? firstDiff(r.json, want) : JSON.stringify(r).slice(0, 300));
  }
  // Examples-only edit: same source, so the session skips the re-import.
  const good = header + cases[3][1];
  const r2 = await s.run({ source: good, harness, examples: ['9876'] });
  check('examples-only edit -> run', r2.phase === 'run' && JSON.parse(r2.json).examples[0].value === '[9,8,7,6]', JSON.stringify(r2).slice(0, 300));
  // The limit: 0 keeps whole values, the default cuts at 200 characters.
  const long = '1'.repeat(300);
  const whole = JSON.parse((await s.run({ source: good, harness, examples: [long], limit: 0 })).json).examples[0].value;
  const cut = JSON.parse((await s.run({ source: good, harness, examples: [long] })).json).examples[0].value;
  check('limit 0 keeps the whole value', whole.length === 601, 'length ' + whole.length);
  check('default limit cuts at 200', cut.length === 203 && cut.endsWith('...'), 'length ' + cut.length);
  console.log(failed ? failed + ' failed' : 'all passed');
  process.exit(failed ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(2); });
