// Runs inside the benchmark page; called from bench.cjs with page.evaluate.
/** @type {any} */
const page = window; // client.js, loaded before this script, defines WorkerClient here
async function text(url) { const r = await fetch(url); if (!r.ok) throw new Error(url + ' ' + r.status); return r.text(); }

function stats(xs) {
  const s = [...xs].sort((a, b) => a - b);
  const q = (p) => s[Math.min(s.length - 1, Math.ceil(p * s.length) - 1)];
  return { n: s.length, min: s[0], median: q(0.5), p95: q(0.95), max: s[s.length - 1] };
}

page.bench = async ({ grammar, build, heap, edits }) => {
  const source = await text(`/grammars/${grammar}/UserParser.hs`);
  const harness = await text('/hs/Harness.hs');
  const examples = JSON.parse(await text(`/grammars/${grammar}/examples.json`));
  const t0 = performance.now();
  const c = new page.WorkerClient({ workerUrl: `/web/worker.js?build=${build}&heap=${heap}`, timeoutMs: 120000, spare: false });
  await c.active.ready;
  const bootMs = performance.now() - t0;
  const first = await c.run({ source, harness, examples });
  const coldToFirstMs = performance.now() - t0;
  const out = { grammar, heap, bootMs, coldToFirstMs, first: { wallMs: first.wallMs, timings: first.timings, phase: first.phase }, firstJson: first.json };
  // Warm edits: each run differs from the previous one by one character.
  const warm = [], warmCompile = [], warmRun = [];
  for (let i = 0; i < edits; i++) {
    const r = await c.run({ source: source + '\n-- ' + (i % 2 ? 'a' : 'b') + '\n', harness, examples });
    if (r.phase !== 'run') throw new Error('warm run ' + i + ': ' + r.phase);
    warm.push(r.wallMs); warmCompile.push(r.timings.compile); warmRun.push(r.timings.run);
  }
  out.warm = stats(warm); out.warmCompile = stats(warmCompile); out.warmRun = stats(warmRun);
  // Editing a test string only: the module is unchanged, so nothing recompiles.
  const lastSource = source + '\n-- ' + ((edits - 1) % 2 ? 'a' : 'b') + '\n';
  const exEdit = [];
  for (let i = 0; i < Math.max(edits, 1); i++) {
    const ex = examples.slice();
    ex[0] = examples[0] + (i % 2 ? ' ' : '  ');
    const r = await c.run({ source: lastSource, harness, examples: ex });
    if (r.phase !== 'run') throw new Error('example edit ' + i + ': ' + r.phase);
    exEdit.push(r.wallMs);
  }
  out.exampleEdit = stats(exEdit);
  // Unchanged source, large inputs: the cost of running the parser.
  for (const size of ['1k', '100k']) {
    const input = await text(`/inputs/${grammar}/${size}.txt`);
    const times = [];
    let r;
    for (let i = 0; i < 3; i++) { r = await c.run({ source: lastSource, harness, examples: [input] }); times.push(r.wallMs); }
    const parsedOk = !!r.json && JSON.parse(r.json).examples[0].status === 'ok';
    out['input' + size] = { bytes: input.length, wallMs: stats(times), lastTimings: r.timings, parsedOk, status: (r.json || r.phase).slice(0, 120) };
  }
  c.active.worker.terminate();
  return out;
};

// Issue #6: runaway programs, the heap cap, and kill-and-replace.
page.runaway = async ({ build, heap, timeoutMs, cases }) => {
  const harness = await text('/hs/Harness.hs');
  const good = await text('/grammars/date/UserParser.hs');
  const c = new page.WorkerClient({ workerUrl: `/web/worker.js?build=${build}&heap=${heap}`, timeoutMs, spare: true });
  await c.active.ready; await c.spare.ready;
  await c.run({ source: good, harness, examples: ['2026-12-19'] });
  const res = [];
  for (const [name, source, examples] of cases) {
    const nEvents = c.events.length;
    const r = await c.run({ source, harness, examples });
    const ev = c.events.length > nEvents ? c.events[c.events.length - 1] : null;
    // The next run goes to the replacement worker, which has not compiled anything yet.
    const t = performance.now();
    const after = await c.run({ source: good, harness, examples: ['2026-12-19'] });
    // A program that throws in every example (ManyEmpty: parsec's own `many`
    // check) is a run whose examples all have status "exception".
    const statuses = r.phase === 'run' ? JSON.parse(r.json).examples.map((/** @type {any} */ x) => x.status) : [];
    res.push({ name, phase: r.phase, reason: r.reason, statuses, wallMs: r.wallMs, swapMs: ev ? ev.swapMs : null,
               nextRunPhase: after.phase, nextRunMs: performance.now() - t });
  }
  // Time for a fresh spare to boot.
  const t = performance.now();
  await c.spare.ready;
  res.push({ name: 'spare ready after last replace', waitMs: performance.now() - t, spareBootMs: c.spare.bootMs });
  return res;
};
