// The e2e test page's script: loads the Rust worker client and exposes a
// small API on window.p101 for runtime/e2e/e2e.cjs to call.
// @ts-ignore -- wasm-bindgen writes client/ when make-site.sh lays out the site
import init, { JsClient } from './client/worker_client.js';

await init();

const here = new URL('.', location.href);

// Counts the workers the clients start, so a test can tell the same worker
// answering from a new one that replaced it.
let spawned = 0;
const RealWorker = window.Worker;
window.Worker = class extends RealWorker {
  /** @param {ConstructorParameters<typeof Worker>} args */
  constructor(...args) { super(...args); spawned++; }
};
/** @type {Map<string, any>} */
const clients = new Map();
/** @type {Map<number, Promise<any>>} */
const pending = new Map();

/** @type {any} */ (window).p101 = {
  /**
   * @param {string} name
   * @param {Record<string, unknown>} [settings] overrides of the defaults
   * @param {string} [workerScript]
   */
  make(name, settings = {}, workerScript = 'worker/worker.js') {
    const engine = {
      id: 'parsec-traced',
      buildUrl: new URL('build/', here).href,
      harnessUrl: new URL('build/Harness.hs', here).href,
      harnessVersion: 1,
    };
    clients.set(name, new JsClient(new URL(workerScript, here).href, JSON.stringify({ engine, ...settings })));
  },
  /**
   * Starts a run. Returns its id; `answer(id)` resolves with its answer,
   * what `compiled` said, and how long the answer took.
   * @param {string} name
   * @param {string} source
   * @param {string[]} examples
   * @param {Record<string, unknown>} [options]
   */
  start(name, source, examples, options = {}) {
    const c = clients.get(name);
    const t0 = performance.now();
    /** @type {boolean[]} */
    const compiled = [];
    /** @type {(v: any) => void} */
    let resolve = () => {};
    const done = new Promise((r) => { resolve = r; });
    const id = c.run(source, examples, JSON.stringify(options), (/** @type {boolean} */ ok) => compiled.push(ok),
      (/** @type {string} */ a) => resolve({ answer: JSON.parse(a), compiled, ms: performance.now() - t0 }));
    pending.set(id, done);
    return id;
  },
  /** @param {number} id */
  answer(id) { return pending.get(id); },
  /**
   * Starts a run and waits for its answer.
   * @param {string} name
   * @param {string} source
   * @param {string[]} examples
   * @param {Record<string, unknown>} [options]
   */
  run(name, source, examples, options = {}) {
    return pending.get(this.start(name, source, examples, options));
  },
  /** @param {string} name @param {number} id */
  cancel(name, id) { clients.get(name).cancel(id); },
  /** @param {string} name */
  status(name) { return clients.get(name).status(); },
  /** @param {string} name */
  workers(name) { return clients.get(name).worker_count(); },
  // How many workers have been started on this page, by any client.
  spawned() { return spawned; },
  // Frees a client, which terminates its workers.
  /** @param {string} name */
  drop(name) { clients.get(name).free(); clients.delete(name); },
};
/** @type {any} */ (window).p101ready = true;
