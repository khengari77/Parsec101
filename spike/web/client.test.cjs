// Unit tests for WorkerClient (client.js) with a fake Worker, so the boot,
// crash and queueing rules are checked without the MicroHs build.
// Run: node --test spike/web/client.test.cjs
const test = require('node:test');
const assert = require('node:assert');

// How each new fake worker behaves, in creation order. A plan is
// { boot: 'ready' | 'crash' | 'error' | 'never', runMs, runs: [phase...] }.
/** @type {any[]} */
let plans = [];
/** @type {any[]} */
let created = [];
const DEFAULT = { boot: 'ready', runMs: 5 };

class FakeWorker {
  constructor(url) {
    this.url = url;
    this.plan = plans.shift() || DEFAULT;
    /** @type {Record<string, Function[]>} */
    this.listeners = { message: [], error: [] };
    this.terminated = false;
    this.busyUntil = 0;
    this.runs = 0;
    created.push(this);
    setTimeout(() => {
      if (this.plan.boot === 'ready') this.emit('message', { data: { type: 'ready' } });
      else if (this.plan.boot === 'crash') this.emit('message', { data: { type: 'crash', reason: 'abort boot' } });
      else if (this.plan.boot === 'error') this.emit('error', { message: 'script failed', preventDefault() {} });
    }, 1);
  }

  addEventListener(type, fn) { this.listeners[type].push(fn); }

  emit(type, e) { if (!this.terminated) for (const fn of this.listeners[type]) fn(e); }

  // Serial, like the real worker: a run starts when the previous one ends.
  postMessage(m) {
    const phase = (this.plan.runs && this.plan.runs[this.runs]) || 'run';
    this.runs++;
    const start = Math.max(Date.now(), this.busyUntil);
    this.busyUntil = start + (this.plan.runMs ?? 5);
    // plan.compiled: also send the early `compiled` message (PR 16) halfway through.
    if (this.plan.compiled !== undefined) {
      setTimeout(() => this.emit('message', { data: { type: 'compiled', runId: m.runId, ok: this.plan.compiled } }),
        (this.busyUntil - Date.now()) / 2);
    }
    setTimeout(() => {
      if (phase === 'crash') this.emit('message', { data: { type: 'crash', reason: 'ERR: Out of memory' } });
      else this.emit('message', { data: { type: 'result', runId: m.runId, phase, source: m.source } });
    }, this.busyUntil - Date.now());
  }

  terminate() { this.terminated = true; }
}

/** @type {any} */
const g = globalThis;
g.Worker = FakeWorker;
require('./client.js');
const { WorkerClient } = g;

function client(opts, workerPlans) {
  plans = workerPlans;
  created = [];
  return new WorkerClient(Object.assign({ workerUrl: 'w.js', timeoutMs: 200, bootTimeoutMs: 300 }, opts));
}

const req = (source) => ({ source, examples: ['x'] });

test('a worker that crashes while booting gives a crash, and the next run works', async () => {
  const c = client({ spare: false }, [{ boot: 'crash' }, DEFAULT]);
  const r1 = await c.run(req('a'));
  assert.strictEqual(r1.phase, 'crash');
  assert.strictEqual(r1.reason, 'abort boot');
  const r2 = await c.run(req('b'));
  assert.strictEqual(r2.phase, 'run');
  assert.strictEqual(r2.source, 'b');
});

test('a worker that fails to load gives a crash, not a hang', async () => {
  const c = client({ spare: false }, [{ boot: 'error' }, DEFAULT]);
  const r1 = await c.run(req('a'));
  assert.strictEqual(r1.phase, 'crash');
  assert.match(r1.reason, /script failed/);
  assert.strictEqual((await c.run(req('b'))).phase, 'run');
});

test('a worker that never boots is given up on after the boot timeout', async () => {
  const c = client({ spare: false, bootTimeoutMs: 50 }, [{ boot: 'never' }, DEFAULT]);
  const r1 = await c.run(req('a'));
  assert.strictEqual(r1.phase, 'crash');
  assert.match(r1.reason, /did not start/);
  assert.strictEqual((await c.run(req('b'))).phase, 'run');
});

test('a dead spare is not promoted: a fresh worker replaces it', async () => {
  // Active worker crashes on its first run; the spare died while booting.
  const c = client({ spare: true }, [{ boot: 'ready', runs: ['crash'] }, { boot: 'crash' }, DEFAULT, DEFAULT]);
  await new Promise((r) => { setTimeout(r, 10); }); // let the spare die
  assert.strictEqual(c.spare.dead, true);
  const r1 = await c.run(req('a'));
  assert.strictEqual(r1.phase, 'crash');
  const r2 = await c.run(req('b'));
  assert.strictEqual(r2.phase, 'run');
  assert.strictEqual(c.active.dead, false);
  assert.notStrictEqual(c.spare, null);
});

test('queued runs are timed from their own start, not from when they were asked for', async () => {
  // Each run takes 120 ms against a 200 ms timeout: two at once would put
  // the second at 240 ms if the client sent both straight away.
  const c = client({ spare: false }, [{ boot: 'ready', runMs: 120 }]);
  const [r1, r2] = await Promise.all([c.run(req('a')), c.run(req('b'))]);
  assert.deepStrictEqual([r1.phase, r2.phase], ['run', 'run']);
  assert.deepStrictEqual([r1.source, r2.source], ['a', 'b']);
  assert.strictEqual(created.length, 1, 'no worker was replaced');
});

test('a run that times out replaces the worker, and the next run uses the replacement', async () => {
  const c = client({ spare: true }, [{ boot: 'ready', runMs: 1000 }, DEFAULT, DEFAULT]);
  const r1 = await c.run(req('slow'));
  assert.strictEqual(r1.phase, 'timeout');
  assert.strictEqual(created[0].terminated, true);
  const r2 = await c.run(req('b'));
  assert.strictEqual(r2.phase, 'run');
});

test('the early compiled message reaches the run that asked, before its result', async () => {
  const c = client({ spare: false }, [{ boot: 'ready', runMs: 40, compiled: true }]);
  /** @type {string[]} */
  const seen = [];
  const [r1, r2] = await Promise.all([
    c.run(req('a'), (ok) => seen.push('a compiled ' + ok)).then((r) => { seen.push('a result'); return r; }),
    c.run(req('b'), (ok) => seen.push('b compiled ' + ok)).then((r) => { seen.push('b result'); return r; }),
  ]);
  assert.deepStrictEqual([r1.phase, r2.phase], ['run', 'run']);
  assert.deepStrictEqual(seen, ['a compiled true', 'a result', 'b compiled true', 'b result']);
});
