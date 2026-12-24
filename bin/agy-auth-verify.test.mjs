import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';

const script = new URL('./agy-auth-verify.sh', import.meta.url).pathname;
const mkfifo = spawnSync('bash', ['-c', 'command -v mkfifo'], { encoding: 'utf8' }).stdout.trim();
const sleep = spawnSync('bash', ['-c', 'command -v sleep'], { encoding: 'utf8' }).stdout.trim();
const basePath = process.env.PATH;

function fixture(sleepMode = 'fast', agyMode = 'success') {
  const root = mkdtempSync(join(tmpdir(), 'agy-auth-verify-test-'));
  const bin = join(root, 'bin');
  const home = join(root, 'home');
  const tmp = join(root, 'tmp');
  mkdirSync(bin);
  mkdirSync(home);
  mkdirSync(tmp);

  const modeLog = join(root, 'fifo-parent-mode');
  writeFileSync(join(bin, 'mkfifo'), `#!/bin/sh\nmode=$(stat -c %a "$(dirname "$1")") || exit 2\nprintf '%s\\n' "$mode" >>"$FIFO_MODE_LOG"\nexec ${mkfifo} "$@"\n`);
  writeFileSync(join(bin, 'agy'), `#!/bin/sh\nIFS= read -r first || exit 2\nif [ "$AGY_TEST_MODE" = signal ]; then exit 0; fi\nprintf '%s\\n' '{"jsonrpc":"2.0","id":0,"result":{}}'\nIFS= read -r second || exit 2\nprintf '%s\\n' '{"jsonrpc":"2.0","id":1,"result":{"sessionId":"test-session"}}'\n`);
  writeFileSync(
    join(bin, 'sleep'),
    sleepMode === 'block'
      ? `#!/bin/sh\n: >"$SLEEP_MARKER"\nexec ${sleep} 30\n`
      : `#!/bin/sh\nexec ${sleep} 0.1\n`,
  );
  for (const name of ['mkfifo', 'agy', 'sleep']) chmodSync(join(bin, name), 0o700);
  return {
    root,
    home,
    tmp,
    modeLog,
    sleepMarker: join(root, 'sleep-started'),
    env: {
      ...process.env,
      HOME: home,
      AGY: join(bin, 'agy'),
      TMPDIR: tmp,
      PATH: `${bin}:${basePath}`,
      FIFO_MODE_LOG: modeLog,
      SLEEP_MARKER: join(root, 'sleep-started'),
      AGY_TEST_MODE: agyMode,
    },
  };
}

function waitForFile(path, timeoutMs = 3000) {
  const started = Date.now();
  while (!existsSync(path)) {
    if (Date.now() - started > timeoutMs) throw new Error(`timed out waiting for ${path}`);
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 10);
  }
}

test('uses an atomically private FIFO directory and cleans it on normal completion', () => {
  const f = fixture();
  try {
    const result = spawnSync('bash', [script], { encoding: 'utf8', env: f.env, timeout: 5000 });
    assert.equal(
      result.status,
      0,
      `${result.stderr}\n${readFileSync(join(f.home, '.local/state/fleet/agy-auth-verify.log'), 'utf8')}`,
    );
    assert.equal(readFileSync(f.modeLog, 'utf8').trim(), '700');
    assert.deepEqual(readdirSync(f.tmp), []);
  } finally {
    rmSync(f.root, { recursive: true, force: true });
  }
});

test('cleans the private FIFO directory when the script receives TERM', async () => {
  const f = fixture('block', 'signal');
  try {
    const child = spawn('bash', [script], { env: f.env, detached: true, stdio: 'ignore' });
    waitForFile(f.sleepMarker);
    process.kill(-child.pid, 'SIGTERM');
    await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('script did not exit after TERM')), 3000);
      child.once('error', reject);
      child.once('close', () => {
        clearTimeout(timer);
        resolve();
      });
    });
    assert.deepEqual(readdirSync(f.tmp), []);
  } finally {
    rmSync(f.root, { recursive: true, force: true });
  }
});
