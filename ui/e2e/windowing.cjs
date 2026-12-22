// The windowed lists of a long trace in headless Chrome, on a fixture page
// (no worker):
//   node ui/e2e/windowing.cjs DIST_DIR CHROME TRACES_DIR [CASE[:ROUNDS] ...]
//
// DIST_DIR is a release site (ui/scripts/dev.sh build --release). TRACES_DIR
// holds long-input.txt, long-cap2000.json and long-cap50000.json, written by
// `node spike/bench/runtime-cost.cjs BUILD/parsec TRACES_DIR`; the expr
// fixture page shows them in place of its own. With no CASE, all four:
//
//   raf-explain   scroll the Explanation somewhere new, then edit the test
//                 string while the frame of its measure is pending: the edit
//                 rebuilds the panel, and the frame must not read its dead
//                 signals (a panic, and a dead page until a reload)
//   raf-debugger  the same for the debugger timeline's reveal, while Play runs
//   rail-top      close the Match info section above the Explanation, the
//                 rail at its top: the Explanation comes up into view without
//                 a scroll, and its sentences must be drawn there
//   anchor-end    End on the rail with the end of the Explanation in view and
//                 its last sentences taller than the first: the scroll that
//                 keeps the sentence at the top of the view in place must not
//                 be cut short by the list's old, shorter padding
//
// ROUNDS is how many times a case tries; it stops at the first failure.
// Exits 1 if a case fails.
'use strict';
/* global window, document, requestAnimationFrame, getComputedStyle, MutationObserver, HTMLElement -- used only in the functions that run in the page */
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const { chromium } = require('playwright');

/** @type {Record<string, number>} */
const ROUNDS = { 'raf-explain': 8, 'raf-debugger': 8, 'rail-top': 2, 'anchor-end': 2 };
const [distDir, chromePath, traces, ...asked] = process.argv.slice(2);
const cases = (asked.length ? asked : Object.keys(ROUNDS)).map((a) => {
  const [name, n] = a.split(':');
  return { name, rounds: n ? Number(n) : ROUNDS[name] };
});
if (!distDir || !chromePath || !traces || cases.some((c) => !(c.name in ROUNDS) || !(c.rounds > 0))) {
  console.error(`usage: node ui/e2e/windowing.cjs DIST_DIR CHROME TRACES_DIR [CASE[:ROUNDS] ...], CASE one of ${Object.keys(ROUNDS).join(', ')}`);
  process.exit(2);
}

/** @type {Record<string, string>} */
const TYPES = {
  '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.wasm': 'application/wasm',
  '.css': 'text/css', '.json': 'application/json', '.txt': 'text/plain', '.svg': 'image/svg+xml',
  '.png': 'image/png', '.ico': 'image/x-icon', '.woff2': 'font/woff2',
};
const root = path.resolve(distDir);
const server = http.createServer((req, res) => {
  let p = decodeURIComponent(new URL(req.url || '/', 'http://x').pathname);
  if (p.endsWith('/')) p += 'index.html';
  const f = path.join(root, p);
  if (!f.startsWith(root + path.sep) || !fs.existsSync(f) || !fs.statSync(f).isFile()) {
    res.writeHead(404);
    res.end();
    return;
  }
  res.writeHead(200, { 'content-type': TYPES[path.extname(f)] || 'application/octet-stream' });
  fs.createReadStream(f).pipe(res);
});

const EXPLAIN = '[data-panel="explain"] ul[aria-label="Explanation"]';
const TIMELINE = '[data-panel="debugger"] ul[aria-label="Attempt timeline"]';

// In the page, before its own scripts: lets a test hold the page's animation
// frames. While they are held, a frame asked for is kept in a queue (with its
// id) instead of being scheduled, and cancelling it takes it out of the
// queue; release schedules what is still queued. So an edit can land while
// a frame is surely pending, and a frame its owner forgot to cancel runs
// after the owner is gone. A frame asked for from the wasm (the app's, not
// the editor's) is marked as such, by the stack that asked for it.
function holdFrames() {
  const raf = window.requestAnimationFrame.bind(window);
  const caf = window.cancelAnimationFrame.bind(window);
  /** @type {Map<number, {cb: FrameRequestCallback, app: boolean}>} */
  const held = new Map();
  // A held frame let go, by its held id: the id of its real frame.
  /** @type {Map<number, number>} */
  const released = new Map();
  let holding = false;
  // Held ids are negative, so they can't be taken for real ones.
  let next = -1;
  window.requestAnimationFrame = (cb) => {
    if (!holding) return raf(cb);
    const id = next--;
    held.set(id, { cb, app: /\.wasm|wasm-function|wasm:\/\//.test(String(new Error().stack)) });
    return id;
  };
  window.cancelAnimationFrame = (id) => {
    if (held.delete(id)) return;
    const real = released.get(id);
    released.delete(id);
    caf(real ?? id);
  };
  /** @type {any} */ (window).p101Frames = {
    hold() {
      holding = true;
    },
    /** The held frames the app asked for, by id. */
    app: () => [...held].filter(([, f]) => f.app).map(([id]) => id),
    has: (/** @type {number} */ id) => held.has(id),
    release() {
      holding = false;
      for (const [id, f] of held) {
        released.set(id, raf((t) => {
          released.delete(id);
          f.cb(t);
        }));
      }
      held.clear();
    },
  };
}

/** @param {import('playwright').Page} page @param {number} [n] */
const frames = (page, n = 2) => page.evaluate((k) => new Promise((r) => {
  /** @param {number} i */
  const step = (i) => (i === 0 ? r(0) : requestAnimationFrame(() => step(i - 1)));
  step(k);
}), n);

/**
 * With the page's frames held: waits (up to 3 s) for the app to ask for a
 * frame, then types `ch` into the focused editor and waits (up to 5 s) for
 * the edit to take `list` out of the page, its owner gone. Whether a frame
 * was held when the edit landed, whether the list went, and how many of the
 * app's frames held at the edit are still queued: those its owner did not
 * cancel, which run when the frames are released.
 * @param {import('playwright').Page} page @param {string} ch @param {string} list
 */
const typeWhileHeld = (page, ch, list) => page.evaluate(([c, sel]) => new Promise((resolve) => {
  const held = /** @type {any} */ (window).p101Frames;
  const ul = document.querySelector(sel);
  const t0 = Date.now();
  const typed = () => {
    const before = held.app();
    document.execCommand('insertText', false, c);
    const t1 = Date.now();
    const gone = () => {
      if (ul && ul.isConnected && Date.now() - t1 < 5000) {
        setTimeout(gone, 10);
        return;
      }
      resolve({ held: true, gone: Boolean(ul) && !ul?.isConnected, kept: before.filter((/** @type {number} */ id) => held.has(id)).length });
    };
    gone();
  };
  const poll = () => {
    if (held.app().length > 0) typed();
    else if (Date.now() - t0 > 3000) resolve({ held: false, gone: false, kept: 0 });
    else setTimeout(poll, 5);
  };
  poll();
}), [ch, list]);

/** @param {import('playwright').Page} page @param {number} [timeout] */
const explainDrawn = (page, timeout = 120000) => page.waitForSelector(`${EXPLAIN} li`, { timeout });

/**
 * Sets the debugger's Play to `on`. Play goes on across an edit and stops by
 * itself at the last step, so the button's label depends on timing.
 * @param {import('playwright').Page} page @param {boolean} on
 */
async function setPlaying(page, on) {
  const button = page.locator('[data-panel="debugger"] button[aria-pressed]');
  if ((await button.getAttribute('aria-pressed')) !== String(on)) await button.click();
}

/**
 * Edits the test string while a frame is pending, `rounds` times, after
 * scrolling the Explanation (raf-explain) or pressing Play (raf-debugger).
 * @param {import('playwright').Page} page @param {string} name @param {number} rounds
 * @param {string[]} errors @param {(msg: string) => void} fail
 */
async function editWhilePending(page, name, rounds, errors, fail) {
  const debug = name === 'raf-debugger';
  const tests = page.locator('[data-panel="tests"] .cm-content').first();
  if (debug) {
    await page.locator('.p101-segment', { hasText: 'Debugger' }).click();
    await page.waitForSelector('[data-panel="debugger"] [role=treeitem]', { timeout: 120000 });
    await page.locator('[data-panel="debugger"] select').selectOption('80');
  }
  // The caret at the end of the test string.
  await tests.click();
  await page.keyboard.press('ControlOrMeta+End');
  let hits = 0;
  let kept = 0;
  for (let i = 0; i < rounds; i++) {
    if (debug) {
      // Nothing else asks for frames now, so the app's frame the edit waits
      // for is the timeline's (the Explanation's measure is settled).
      await frames(page, 3);
      // Play restarts from the first step when it's at the last. Each step
      // it takes asks for a frame, which is held from now on.
      await setPlaying(page, true);
    }
    // Play took the focus; the caret is still at the end of the test string.
    await tests.focus();
    await page.evaluate(() => /** @type {any} */ (window).p101Frames.hold());
    /** @type {{held: boolean, gone: boolean, kept: number}} */
    let r;
    try {
      if (!debug) {
        // Somewhere new in the list: sentences not measured yet, so the
        // scroll asks for a frame for the measure.
        await page.evaluate(([sel, k]) => {
          const rail = /** @type {HTMLElement} */ (document.querySelector('.p101-right-rail'));
          const ul = /** @type {HTMLElement} */ (document.querySelector(String(sel)));
          const y = ul.getBoundingClientRect().top - rail.getBoundingClientRect().top + rail.scrollTop;
          rail.scrollTop = y + 1500 + ((Number(k) * 2477) % Math.max(1, ul.offsetHeight - 3000));
        }, [EXPLAIN, i]);
      }
      r = await typeWhileHeld(page, 'x', debug ? TIMELINE : EXPLAIN);
    } finally {
      // A frame that outlived its owner runs now, and reads its dead signals.
      await page.evaluate(() => /** @type {any} */ (window).p101Frames.release());
    }
    await frames(page, 3);
    if (errors.length) return fail(`round ${i}: ${errors.join(' | ')}`);
    if (!r.held) {
      // Why the app asked for no frame: Play off, or Play at the last step.
      const why = await page.evaluate(() => {
        const play = document.querySelector('[data-panel="debugger"] button[aria-pressed]');
        const step = /** @type {HTMLInputElement | null} */ (document.querySelector('[data-panel="debugger"] input[aria-label="Step"]'));
        const rail = document.querySelector('.p101-right-rail');
        return `Play aria-pressed ${play?.getAttribute('aria-pressed')}, step ${step ? `${step.value} of ${step.max}` : 'none'}, rail at ${rail?.scrollTop}`;
      });
      console.log(`${name} round ${i}: the app asked for no frame in 3 s (${why})`);
      if (debug) await setPlaying(page, false);
      continue;
    }
    if (!r.gone) return fail(`round ${i}: the edit did not take the ${debug ? 'timeline' : 'Explanation'} out of the page`);
    hits += 1;
    kept += r.kept;
    // Undo the edit: the entry matches its text again, and the panels come back.
    await tests.focus();
    await page.keyboard.press('Backspace');
    if (!(await explainDrawn(page, 10000).then(() => true, () => false))) return fail(`round ${i}: the Explanation did not come back`);
    if (debug && !(await page.waitForSelector('[data-panel="debugger"] [role=treeitem]', { timeout: 10000 }).then(() => true, () => false))) {
      return fail(`round ${i}: the timeline did not come back`);
    }
    await frames(page, 2);
  }
  console.log(`${name}: ${hits} of ${rounds} edits landed while a frame was pending (${kept} of the app's frames outlived the edit)`);
  if (hits === 0) fail('no edit landed while a frame was pending, so this proved nothing');
  return undefined;
}

/**
 * Where the Explanation is in the rail, and how much of the part in view has
 * no sentence drawn.
 * @param {import('playwright').Page} page
 */
const explainInView = (page) => page.evaluate((sel) => {
  const rail = /** @type {HTMLElement} */ (document.querySelector('.p101-right-rail'));
  const ul = /** @type {HTMLElement} */ (document.querySelector(sel));
  const rr = rail.getBoundingClientRect();
  const ur = ul.getBoundingClientRect();
  const lo = Math.max(rr.top, ur.top);
  const hi = Math.min(rr.bottom, ur.bottom);
  const spans = [...ul.children].map((li) => li.getBoundingClientRect()).filter((b) => b.bottom > lo && b.top < hi)
    .map((b) => [Math.max(lo, b.top), Math.min(hi, b.bottom)]).sort((x, y) => x[0] - y[0]);
  let covered = 0;
  let at = lo;
  for (const [t, b] of spans) {
    if (b > at) {
      covered += b - Math.max(at, t);
      at = b;
    }
  }
  const inView = Math.max(0, hi - lo);
  return { scrollTop: Math.round(rail.scrollTop), top: Math.round(ur.top - rr.top), inView: Math.round(inView), blank: Math.round(inView - covered), drawn: spans.length };
}, EXPLAIN);

/**
 * The rail at its top, the Explanation far below it under the span tree;
 * then the section above it (Match info, with the span tree) closed from
 * its header, which is in view: the Explanation comes up to just under it
 * with no scroll (at 0 there is nothing to anchor). The window is tall, so more of the Explanation comes
 * into view than the overscan drawn from its top while it was below.
 * @param {import('playwright').Page} page @param {number} rounds @param {(msg: string) => void} fail
 */
async function railTop(page, rounds, fail) {
  for (let i = 0; i < rounds; i++) {
    if (i > 0) {
      await page.reload();
      await explainDrawn(page);
      await frames(page, 3);
    }
    await page.evaluate(() => {
      /** @type {HTMLElement} */ (document.querySelector('.p101-right-rail')).scrollTop = 0;
    });
    await frames(page, 4);
    const before = await explainInView(page);
    const closed = await page.evaluate(() => {
      /** @type {Element | null} */
      let sec = document.querySelector('[data-panel="explain"]');
      while (sec && (sec = sec.previousElementSibling)) {
        if (sec.querySelector('ul[aria-label="Span tree"]')) {
          const header = sec.querySelector(':scope > .p101-rail-header[aria-expanded="true"]');
          if (header instanceof HTMLElement) header.click();
          return Boolean(header);
        }
      }
      return false;
    });
    await frames(page, 2);
    await page.waitForTimeout(300);
    await frames(page, 2);
    const after = await explainInView(page);
    console.log(`rail-top round ${i}: Match info closed (${closed}): ${JSON.stringify(before)} -> ${JSON.stringify(after)}`);
    if (!closed) return fail(`round ${i}: no open Match info section to close`);
    if (after.inView < 300) return fail(`round ${i}: the Explanation did not come into view (${after.inView} px)`);
    if (after.blank > 40) return fail(`round ${i}: ${after.blank} of the ${after.inView} px of the Explanation in view have no sentence drawn`);
  }
  return undefined;
}

/**
 * End on the rail, the sections after the Explanation closed so that the
 * end of the list is in view, and the sentences past the first 100 made
 * 80 px taller (as sentences that wrap more would be): when the end is
 * measured the guess for the rest goes up, the list grows under the
 * sentence at the top of the view, and the rail scrolls down to keep it.
 * @param {import('playwright').Page} page @param {number} rounds @param {(msg: string) => void} fail
 */
async function anchorEnd(page, rounds, fail) {
  for (let i = 0; i < rounds; i++) {
    if (i > 0) {
      await page.reload();
      await explainDrawn(page);
    }
    await frames(page, 3);
    await page.evaluate(() => {
      /** @type {Element | null} */
      const explain = document.querySelector('[data-panel="explain"]');
      let sec = explain?.closest('.p101-rail-section') ?? explain;
      while (sec && (sec = sec.nextElementSibling)) {
        const header = sec.querySelector(':scope > .p101-rail-header[aria-expanded="true"]');
        if (header instanceof HTMLElement) header.click();
      }
    });
    await frames(page, 3);
    const log = await page.evaluate((sel) => new Promise((resolve) => {
      const rail = /** @type {HTMLElement} */ (document.querySelector('.p101-right-rail'));
      const ul = /** @type {HTMLElement} */ (document.querySelector(sel));
      /** @type {{tag: string, scrollTop: number, max: number, padBottom: number, topK: number | null}[]} */
      const out = [];
      /** @param {string} tag */
      const sample = (tag) => {
        const rr = rail.getBoundingClientRect();
        const first = [...ul.children].find((li) => li.getBoundingClientRect().bottom > rr.top);
        out.push({
          tag,
          scrollTop: Math.round(rail.scrollTop),
          max: rail.scrollHeight - rail.clientHeight,
          padBottom: Math.round(parseFloat(getComputedStyle(ul).paddingBottom)),
          topK: first instanceof HTMLElement ? Number(first.dataset.k) : null,
        });
      };
      const style = document.createElement('style');
      style.textContent = '.p101-e2e-tall { padding-bottom: 80px !important; }';
      document.head.append(style);
      new MutationObserver(() => {
        for (const li of ul.children) if (li instanceof HTMLElement && Number(li.dataset.k) >= 100) li.classList.add('p101-e2e-tall');
      }).observe(ul, { childList: true });
      rail.scrollTop = rail.scrollHeight;
      sample('End');
      let n = 0;
      const step = () => {
        sample(`frame ${n}`);
        if (++n < 30) requestAnimationFrame(step);
        else resolve(out);
      };
      requestAnimationFrame(step);
    }), EXPLAIN);
    const end = log[log.length - 1];
    for (const s of [...log.slice(0, 4), end]) console.log(`anchor-end round ${i}: ${JSON.stringify(s)}`);
    // Still at the end: the last sentence drawn (no padding below the drawn
    // ones), and at the top of the view about the sentence that was there
    // when the end was first drawn.
    const first = log.find((s) => s.topK !== null);
    if (end.padBottom !== 0 || !first || end.topK === null || Math.abs(end.topK - Number(first.topK)) > 20) {
      return fail(`round ${i}: after End the view shows sentence ${end.topK} (first ${first?.topK}), with ${end.padBottom} px of the list below the drawn sentences`);
    }
  }
  return undefined;
}

(async () => {
  await new Promise((r) => { server.listen(0, '127.0.0.1', () => r(0)); });
  const addr = /** @type {import('node:net').AddressInfo} */ (server.address());
  const base = `http://127.0.0.1:${addr.port}/`;
  const browser = await chromium.launch({ executablePath: chromePath, args: ['--headless=new'] });
  const long = fs.readFileSync(path.join(traces, 'long-input.txt'), 'utf8');
  const failed = [];
  for (const { name, rounds } of cases) {
    const t0 = Date.now();
    const cap = name === 'anchor-end' ? 'cap50000' : 'cap2000';
    const page = await browser.newPage({ viewport: { width: 1600, height: name === 'rail-top' ? 3000 : 1000 } });
    /** @type {string[]} */
    const errors = [];
    page.on('pageerror', (e) => errors.push(`pageerror ${String(e).slice(0, 300)}`));
    page.on('console', (m) => {
      if (m.type() === 'error' || /panicked|disposed/.test(m.text())) errors.push(`console ${m.text().slice(0, 300)}`);
    });
    await page.addInitScript(holdFrames);
    const trace = fs.readFileSync(path.join(traces, `long-${cap}.json`));
    await page.route('**/fixtures/golden/expr.json', (r) => r.fulfill({ contentType: 'application/json', body: trace }));
    await page.route('**/fixtures/grammars/expr/examples.json', (r) => r.fulfill({ contentType: 'application/json', body: JSON.stringify([long]) }));
    await page.goto(base + '?fixture=expr');
    await explainDrawn(page);
    await frames(page);
    let ok = true;
    /** @param {string} msg */
    const fail = (msg) => {
      ok = false;
      console.log(`FAIL ${name}: ${msg}`);
    };
    if (name === 'raf-explain' || name === 'raf-debugger') await editWhilePending(page, name, rounds, errors, fail);
    else if (name === 'rail-top') await railTop(page, rounds, fail);
    else await anchorEnd(page, rounds, fail);
    if (ok && errors.length) fail(errors.join(' | '));
    await page.close();
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${name} (${rounds} rounds, ${((Date.now() - t0) / 1000).toFixed(1)} s)`);
    if (!ok) failed.push(name);
  }
  await browser.close();
  server.close();
  console.log(failed.length ? `failed: ${failed.join(', ')}` : 'all checks passed');
  process.exit(failed.length ? 1 : 0);
})().catch((e) => {
  console.error('ERR', String(e).slice(0, 600));
  process.exit(1);
});
