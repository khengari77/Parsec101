// Checks the results of the headless-Chrome runs of the Phase 0 spike
// (spike/bench/bench.cjs and runaway.cjs). Those scripts only measure; this
// turns their output into pass/fail:
//  - for each grammar, the first run in Chrome printed exactly what the GHC
//    build of the same harness prints (from spike/scripts/smoke-native.sh)
//  - 1k and 100k inputs parsed, and warm runs, example edits and the 1k input
//    stay under loose ceilings (CI machines are slow and noisy: these catch a
//    hang or a 5x slowdown, they are not the latency budget)
//  - every runaway program was stopped (timeout, out of memory, or an
//    exception in every example), the next
//    run on the replacement worker worked, and the page stayed responsive
// Usage: node ci/check-browser.cjs BENCH.json RUNAWAY.json SMOKE_DIR
'use strict';
const fs = require('fs');
const path = require('path');

// Exactly these must have run, so a grammar or case that silently drops out fails.
const GRAMMARS = ['date', 'json', 'expr'];
const RUNAWAY_CASES = ['LeftRecursion', 'ManyEmpty', 'Spin', 'Hog'];
const CEILING_MS = { warmMedian: 6000, exampleEditMedian: 3000, input1kMedian: 4000, coldToFirst: 15000 };

const [benchFile, runawayFile, smokeDir] = process.argv.slice(2);
if (!benchFile || !runawayFile || !smokeDir) {
  console.error('usage: node ci/check-browser.cjs BENCH.json RUNAWAY.json SMOKE_DIR');
  process.exit(2);
}
const bench = JSON.parse(fs.readFileSync(benchFile, 'utf8'));
const runaway = JSON.parse(fs.readFileSync(runawayFile, 'utf8'));
let failed = 0;
const rows = [];
function check(name, ok, detail) {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}${ok ? '' : ': ' + detail}`);
  if (!ok) failed++;
}
const ms = (x) => (typeof x === 'number' ? Math.round(x) : NaN);

const same = (a, b) => JSON.stringify([...a].sort()) === JSON.stringify([...b].sort());
const ran = bench.grammars.map((g) => g.grammar);
check(`bench ran exactly ${GRAMMARS.join(', ')}`, same(ran, GRAMMARS), 'ran ' + ran.join(', '));
for (const g of bench.grammars) {
  const ghcOut = fs.readFileSync(path.join(smokeDir, g.grammar, 'ghc.out'), 'utf8').trim();
  const expected = ghcOut.replace(/^@@BEGIN@@/, '').replace(/@@END@@$/, '');
  check(`${g.grammar}: Chrome output equals GHC output`, g.firstJson === expected,
    `\n  chrome: ${String(g.firstJson).slice(0, 300)}\n  ghc:    ${expected.slice(0, 300)}`);
  check(`${g.grammar}: 1k input parsed`, g.input1k.parsedOk === true, String(g.input1k.status).slice(0, 200));
  check(`${g.grammar}: 100k input parsed`, g.input100k.parsedOk === true, String(g.input100k.status).slice(0, 200));
  for (const [label, value, ceiling] of [
    ['cold to first result', g.coldToFirstMs, CEILING_MS.coldToFirst],
    ['warm edit median', g.warm.median, CEILING_MS.warmMedian],
    ['example edit median', g.exampleEdit.median, CEILING_MS.exampleEditMedian],
    ['1k input median', g.input1k.wallMs.median, CEILING_MS.input1kMedian],
  ]) {
    check(`${g.grammar}: ${label} ${ms(value)} ms <= ${ceiling} ms`, value <= ceiling, `${ms(value)} ms`);
  }
  rows.push(`| ${g.grammar} | ${ms(g.coldToFirstMs)} | ${ms(g.warm.median)} | ${ms(g.exampleEdit.median)} | ${ms(g.input1k.wallMs.median)} | ${ms(g.input100k.wallMs.median)} |`);
}

const cases = runaway.results.filter((r) => 'phase' in r);
const ranCases = cases.map((r) => r.name);
check(`runaway ran exactly ${RUNAWAY_CASES.join(', ')}`, same(ranCases, RUNAWAY_CASES), 'ran ' + ranCases.join(', '));
for (const r of cases) {
  const threw = r.phase === 'run' && r.statuses?.length > 0 && r.statuses.every((/** @type {string} */ s) => s === 'exception');
  check(`runaway ${r.name}: stopped (${threw ? 'an exception in every example' : r.phase})`, threw || ['timeout', 'oom', 'crash', 'runtime-error'].includes(r.phase), r);
  check(`runaway ${r.name}: next run on the new worker works`, r.nextRunPhase === 'run', r.nextRunPhase);
}
check('page responsive after the runaway cases', runaway.tabResponsive === true, String(runaway.tabResponsive));

if (process.env.GITHUB_STEP_SUMMARY) {
  fs.appendFileSync(process.env.GITHUB_STEP_SUMMARY, [
    `### Headless ${bench.browser}, heap ${bench.heap} (not the latency budget: CI machines vary)`,
    '', '| grammar | cold to first (ms) | warm edit median | example edit median | 1k input | 100k input |',
    '| --- | --- | --- | --- | --- | --- |', ...rows, '',
  ].join('\n'));
}
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
