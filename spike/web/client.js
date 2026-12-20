// Main-thread worker client (issues #4 and #6): one active worker plus one
// spare that is already booted, a wall-clock timeout per run, and
// kill-and-replace when a run times out or the runtime crashes.
//
// Runs are queued here and sent to the worker one at a time, so each run's
// timeout counts only its own time in the worker, not time spent waiting
// behind an earlier run (review A of PR 13).
(function (root) {
  'use strict';

  class WorkerClient {
    constructor({ workerUrl, timeoutMs = 5000, bootTimeoutMs = 60000, spare = true }) {
      this.workerUrl = workerUrl;
      this.timeoutMs = timeoutMs;
      this.bootTimeoutMs = bootTimeoutMs;
      this.useSpare = spare;
      this.nextId = 1;
      this.queue = Promise.resolve();
      this.active = this.spawn();
      this.spare = spare ? this.spawn() : null;
      this.events = [];
    }

    // A worker handle. `ready` always settles: with the handle once the
    // worker has booted, or once it has died (a crash before 'ready', or a
    // load error such as a missing script), with `dead` set. A worker that
    // died without settling `ready` would hang every later run.
    spawn() {
      const w = new Worker(this.workerUrl);
      const t0 = performance.now();
      /** @type {any} */
      const h = { worker: w, pending: new Map(), dead: false, reason: null, bootMs: null };
      h.ready = new Promise((resolve) => {
        const die = (reason) => {
          if (h.dead) return;
          h.dead = true;
          h.reason = reason;
          for (const p of h.pending.values()) p.resolve({ phase: 'crash', reason });
          h.pending.clear();
          resolve(h);
        };
        w.addEventListener('message', (e) => {
          const m = e.data;
          if (m.type === 'ready') { h.bootMs = performance.now() - t0; resolve(h); }
          else if (m.type === 'compiled') {
            const p = h.pending.get(m.runId);
            if (p && p.onCompiled) p.onCompiled(m.ok);
          }
          else if (m.type === 'result') {
            const p = h.pending.get(m.runId);
            if (p) { h.pending.delete(m.runId); p.resolve(m); }
          } else if (m.type === 'crash') die(m.reason);
        });
        w.addEventListener('error', (e) => {
          e.preventDefault();
          die('worker: ' + (e.message || 'failed to load'));
        });
      });
      return h;
    }

    // Replace the active worker with the spare, or with a fresh one if there
    // is no spare or the spare has died, and start a new spare.
    replace(why) {
      const t0 = performance.now();
      const old = this.active;
      old.worker.terminate();
      old.dead = true;
      // Runs go one at a time, so nothing should be waiting on the old
      // worker; if something is, answer it now rather than at its timeout
      // (review B of PR 13).
      for (const p of old.pending.values()) p.resolve({ phase: 'crash', reason: 'worker replaced (' + why + ')' });
      old.pending.clear();
      if (this.spare && !this.spare.dead) {
        this.active = this.spare;
      } else {
        if (this.spare) this.spare.worker.terminate();
        this.active = this.spawn();
      }
      this.spare = this.useSpare ? this.spawn() : null;
      this.events.push({ why, swapMs: performance.now() - t0 });
    }

    // Resolves with the worker's result, or with { phase: 'timeout' } or
    // { phase: 'crash', reason }, after which the worker has been replaced.
    // onCompiled(ok) is called when the worker has finished compiling, before
    // the result, if this run recompiles the module.
    run(req, onCompiled) {
      const result = this.queue.then(() => this.runNow(req, onCompiled));
      this.queue = result.catch(() => { /* the caller sees the rejection */ });
      return result;
    }

    async runNow({ source, harness, examples }, onCompiled) {
      const h = this.active;
      const t0 = performance.now();
      // A worker that never boots and never reports dying is given up on
      // after bootTimeoutMs. That is separate from the run timeout, because
      // a cold boot can take longer than a run is allowed to.
      let bootTimer;
      const booted = await Promise.race([
        h.ready.then(() => true),
        new Promise((resolve) => { bootTimer = setTimeout(() => resolve(false), this.bootTimeoutMs); }),
      ]);
      clearTimeout(bootTimer);
      if (!booted || h.dead) {
        const reason = h.reason || 'worker did not start in ' + this.bootTimeoutMs + ' ms';
        if (h === this.active) this.replace('boot');
        return { phase: 'crash', reason, wallMs: performance.now() - t0 };
      }
      const runId = this.nextId++;
      const t1 = performance.now();
      const result = await new Promise((resolve) => {
        const timer = setTimeout(() => { h.pending.delete(runId); resolve({ phase: 'timeout' }); }, this.timeoutMs);
        h.pending.set(runId, { resolve: (m) => { clearTimeout(timer); resolve(m); }, onCompiled });
        h.worker.postMessage({ type: 'run', runId, source, harness, examples });
      });
      result.wallMs = performance.now() - t1;
      // Replace the worker that ran this request, and only if it is still the
      // active one: a late timeout from an earlier run must not kill the
      // healthy replacement (found in review 1 of PR 13).
      if ((result.phase === 'timeout' || result.phase === 'crash') && h === this.active) this.replace(result.phase);
      return result;
    }
  }

  root.WorkerClient = WorkerClient;
})(typeof self !== 'undefined' ? self : globalThis);
