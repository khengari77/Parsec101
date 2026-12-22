'use strict';
// check-repo.sh's rule against a pipe into grep -q (or -m) under pipefail, run
// the way CI runs it: a copy of the script in a throwaway git repository whose
// one tracked script holds the cases below, one per line.
const test = require('node:test');
const assert = require('node:assert');
const { spawnSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const script = fs.readFileSync(path.join(__dirname, 'check-repo.sh'), 'utf8');

// grep exits at its first match, so the writer can get SIGPIPE.
const mustFlag = [
  "printf '%s\\n' a b | grep -q a",
  'x | grep -qxF a',
  'x|grep -q a',
  'if x | grep -q a; then :; fi',
  'x | grep --quiet a',
  'x | grep --silent a',
  'x | grep -E -q a',
  'x | grep -e a -q',
  'x | grep a -q',
  'x | grep --color=never -q a',
  'x | grep -i --quiet a',
  'x | LC_ALL=C grep -q a',
  'x | command grep -q a',
  'x |& grep -q a',
  'x | egrep -q a',
  'x | fgrep -q a',
  'x | /usr/bin/grep -q a',
  'x | grep -m1 a',
  'x | grep -m 1 a',
  'x | grep --max-count=1 a',
  '  x | grep -q a  # a comment after the code',
];

// No pipe into grep, or grep reads all its input.
const mustPass = [
  'if [ -f x ] || grep -q a x; then :; fi',
  'false || grep -q a ci/required-parts',
  'x && grep -q a f',
  '# never write: x | grep -q a',
  '    # indented: x | grep -q a',
  'grep -q a file',
  'grep -qm1 a file',
  'grep -q a <<<"$x"',
  'x | grep a > /dev/null',
  'x | grep -c a',
  'x | grep -v a',
  'x | sort -u | grep -o a',
  "x | grep -E 'a|b'",
  '[ "$(x | grep -c a)" -eq 3 ]',
];

/** Runs `src` as ci/check-repo.sh in a fresh repository holding `files`; returns its status and output. */
function run(src, files) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'p101-check-repo-'));
  try {
    const git = (...args) => spawnSync('git', args, { cwd: dir, encoding: 'utf8' });
    assert.strictEqual(git('init', '-q').status, 0);
    fs.mkdirSync(path.join(dir, 'ci'));
    fs.writeFileSync(path.join(dir, 'ci', 'check-repo.sh'), src, { mode: 0o755 });
    for (const [name, text] of Object.entries(files)) {
      fs.writeFileSync(path.join(dir, name), text, { mode: 0o755 });
    }
    assert.strictEqual(git('add', '.').status, 0);
    const r = spawnSync('bash', [path.join(dir, 'ci', 'check-repo.sh')], { encoding: 'utf8' });
    return { status: r.status, out: r.stdout + r.stderr };
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

const header = ['#!/usr/bin/env bash', 'set -euo pipefail'];

/** The lines of t.sh that check-repo.sh reports. */
function flagged(lines, out) {
  const nums = [...out.matchAll(/::error file=t\.sh::line (\d+):/g)].map((m) => Number(m[1]));
  return nums.map((n) => lines[n - 1]);
}

test('a pipe into grep -q or -m is reported, and nothing else is', () => {
  const lines = [...header, ...mustFlag, ...mustPass];
  const { status, out } = run(script, { 't.sh': lines.join('\n') + '\n' });
  assert.deepStrictEqual(flagged(lines, out), mustFlag, out);
  assert.strictEqual(status, 1, out);
});

test('the rule reads only scripts that set pipefail', () => {
  const { status, out } = run(script, { 't.sh': '#!/bin/sh\nx | grep -q a\n' });
  assert.strictEqual(status, 0, out);
  assert.match(out, /repository hygiene: ok/);
});

test('a clean tree passes', () => {
  const { status, out } = run(script, { 't.sh': [...header, ...mustPass].join('\n') + '\n' });
  assert.strictEqual(status, 0, out);
  assert.match(out, /repository hygiene: ok/);
});

// A pattern that matches nothing, everything, or doesn't compile must not print "ok".
for (const broken of ['(', 'zzz', 'grep', '.']) {
  test(`a broken pattern (${broken}) fails the check instead of passing it`, () => {
    const line = /^pipe_grep_q_re='[^'\n]*'$/m;
    assert.match(script, line, 'check-repo.sh sets pipe_grep_q_re on a line of its own');
    const src = script.replace(line, `pipe_grep_q_re='${broken}'`);
    const { status, out } = run(src, { 't.sh': [...header, 'true'].join('\n') + '\n' });
    assert.strictEqual(status, 1, out);
    assert.doesNotMatch(out, /repository hygiene: ok/);
    assert.match(out, /pattern .* is broken/);
  });
}
