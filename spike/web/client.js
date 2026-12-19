// Main-thread worker client (issues #4 and #6): one active worker plus one
// spare that is already booted, a wall-clock timeout per run, and
// kill-and-replace when a run times out or the runtime crashes.
(function (root) {
  'use strict';

  class WorkerClient {
    constructor({ workerUrl, timeoutMs = 5000, spare = true }) {
      this.workerUrl = workerUrl;
      this.timeoutMs = timeoutMs;
      this.useSpare = spare;
      this.nextId = 1;
      this.active = this.spawn();
      this.spare = spare ? this.spawn() : null;
      this.events = [];
    }

    spawn() {
      const w = new Worker(this.workerUrl);
      const t0 = performance.now();
      /** @type {any} */
      const h = { worker: w, pending: new Map(), dead: false, bootMs: null };
      h.ready = new Promise((resolve) => {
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
          } else if (m.type === 'crash') {
            h.dead = true;
            for (const p of h.pending.values()) p.resolve({ phase: 'crash', reason: m.reason });
            h.pending.clear();
          }
        });
      });
      return h;
    }

    // Replace the active worker with the spare (or a fresh one) and start a new spare.
    replace(why) {
      const t0 = performance.now();
      this.active.worker.terminate();
      this.active.dead = true;
      if (this.spare) { this.active = this.spare; this.spare = this.spawn(); }
      else this.active = this.spawn();
      this.events.push({ why, swapMs: performance.now() - t0 });
    }

    // onCompiled(ok) is called when the worker has finished compiling, before
    // the result, if this run recompiles the module.
    async run({ source, harness, examples }, onCompiled) {
      const h = await this.active.ready;
      const runId = this.nextId++;
      const t0 = performance.now();
      const result = await new Promise((resolve) => {
        const timer = setTimeout(() => { h.pending.delete(runId); resolve({ phase: 'timeout' }); }, this.timeoutMs);
        h.pending.set(runId, { resolve: (m) => { clearTimeout(timer); resolve(m); }, onCompiled });
        h.worker.postMessage({ type: 'run', runId, source, harness, examples });
      });
      result.wallMs = performance.now() - t0;
      // Replace the worker that ran this request, and only if it is still the
      // active one: a late timeout from an earlier run must not kill the
      // healthy replacement (found in review 1 of PR 13).
      if ((result.phase === 'timeout' || result.phase === 'crash') && h === this.active) this.replace(result.phase);
      return result;
    }
  }

  root.WorkerClient = WorkerClient;
})(typeof self !== 'undefined' ? self : globalThis);
