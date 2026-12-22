// The REPL driver (runtime/worker/repl-driver.js) against the fake REPL.
//   node --test runtime/test/repl-driver.test.cjs
'use strict';
const test = require('node:test');
const assert = require('node:assert');
const { ReplDriver } = require('../worker/repl-driver.js');
const { fakeRepl, HISTORY } = require('./fake-repl.cjs');

function setup(opts = {}) {
  const driver = new ReplDriver();
  const fake = fakeRepl(driver, opts);
  driver.attach(fake.Module);
  return { driver, ...fake };
}

test('a command returns the lines it printed', async () => {
  const { driver, files } = setup();
  files['UserParser.hs'] = 'module UserParser (parser) where\n';
  const out = await driver.command('import Harness');
  assert.deepStrictEqual(out, ['mhs> import Harness', 'loaded UserParser (./UserParser.hs)']);
});

test('a finished command leaves no lines behind, however many run', async () => {
  const { driver, files } = setup();
  files['UserParser.hs'] = 'module UserParser (parser) where\n';
  files['ex/nonce'] = 'abcd';
  files['ex/n'] = '1';
  files['ex/0'] = 'x'.repeat(100000);
  for (let i = 0; i < 50; i++) {
    files['ex/nonce'] = 'abcd'; // the harness empties it once read, as Run.hs does
    const out = await driver.command('putStrLn "@@RUNabcd@@" >> Harness.main >> return ()');
    assert.ok(out.some((l) => l.startsWith('@@BEGINabcd@@') && l.length > 100000), 'the result line is returned');
    assert.strictEqual(driver.lines.length, 0, 'after command ' + i);
  }
});

test('lines printed while a command runs are there to read', async () => {
  const { driver, files } = setup();
  files['UserParser.hs'] = 'SLOW';
  files['ex/nonce'] = 'abcd';
  const p = driver.command('putStrLn "@@RUNabcd@@" >> Harness.main >> return ()');
  while (!driver.lines.some((l) => l.startsWith('@@RUN'))) await new Promise((r) => { setTimeout(r, 1); });
  assert.ok(driver.interrupt());
  const out = await p;
  assert.ok(out.includes('*** Exception: user interrupt'));
  assert.strictEqual(driver.lines.length, 0);
});

test('the REPL\'s history file stays empty however many commands run', async () => {
  // MicroHs reads all of ~/.mhsi at every prompt and writes it all back after
  // every line, so a file that grows makes each run slower than the last.
  const { driver, files, links } = setup({ history: true });
  driver.onLine("Welcome to interactive MicroHs! Type ':quit' to quit, ':help' for help");
  await driver.ready();
  for (let i = 0; i < 20; i++) await driver.command('1 + ' + i);
  assert.strictEqual(files[HISTORY] ?? '', '');
  assert.strictEqual(links[HISTORY], '/dev/null');
});
