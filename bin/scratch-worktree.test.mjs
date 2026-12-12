// Tests for per-run scratch worktrees (#11348).
// Run: node --test bin/scratch-worktree.test.mjs
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { add, remove, runId, parseArgs, validatePrefix, blockingChanges, ScratchError } from './scratch-worktree.mjs';

const script = path.join(path.dirname(fileURLToPath(import.meta.url)), 'scratch-worktree.mjs');

const sh = (args, cwd) => {
  const result = spawnSync('git', args, { cwd, encoding: 'utf8' });
  assert.equal(result.status, 0, result.stderr);
  return result.stdout.trim();
};

// A bare "origin" with one commit on main, and a clone of it.
const fixture = () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'scratch-worktree-'));
  const origin = path.join(dir, 'origin.git');
  const seed = path.join(dir, 'seed');
  const repo = path.join(dir, 'repo');
  sh(['init', '-q', '--bare', '-b', 'main', origin], dir);
  sh(['init', '-q', '-b', 'main', seed], dir);
  fs.writeFileSync(path.join(seed, 'README'), 'seed\n');
  sh(['add', 'README'], seed);
  sh(['-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-q', '-m', 'seed'], seed);
  sh(['push', '-q', origin, 'main'], seed);
  sh(['clone', '-q', origin, repo], dir);
  return { dir, seed, repo, root: path.join(dir, 'fleet') };
};

const waitForFile = async (file) => {
  const deadline = Date.now() + 5000;
  while (!fs.existsSync(file) && Date.now() < deadline) await delay(5);
  assert.ok(fs.existsSync(file), `timed out waiting for ${file}`);
};

const startCli = (args, env) => {
  const child = spawn(process.execPath, [script, ...args], { env, stdio: ['ignore', 'pipe', 'pipe'] });
  let stdout = '';
  let stderr = '';
  child.stdout.setEncoding('utf8').on('data', (chunk) => { stdout += chunk; });
  child.stderr.setEncoding('utf8').on('data', (chunk) => { stderr += chunk; });
  const result = new Promise((resolve, reject) => {
    child.once('error', reject);
    child.once('close', (status) => resolve({ status, stdout, stderr }));
  });
  return { child, result };
};

const refused = (code, fragment) => (err) =>
  err instanceof ScratchError && err.code === code && err.message.includes(fragment);

test('run ids carry a UTC timestamp and a random suffix', () => {
  const id = runId(new Date('2026-11-17T18:32:08.123Z'), Buffer.from('a1b2c3d4', 'hex'));
  assert.equal(id, '20261117T183208Z-a1b2c3d4');
  assert.notEqual(runId(), runId());
});

test('prefixes are a single plain path segment', () => {
  assert.equal(validatePrefix('improvement-issue-creator-code-lane-b'), 'improvement-issue-creator-code-lane-b');
  for (const bad of ['', '../x', 'a/b', '-x', 'a b', undefined]) {
    assert.throws(() => validatePrefix(bad), refused(2, '--prefix'));
  }
});

test('two runs of the same task in the same second never share a path', () => {
  const { repo, root } = fixture();
  const now = new Date('2026-11-17T18:32:08Z');
  const first = add({ repo, prefix: 'creator', root, now });
  const second = add({ repo, prefix: 'creator', root, now });
  assert.notEqual(first.path, second.path);
  assert.notEqual(first.token, second.token);
  assert.equal(first.head, sh(['rev-parse', 'origin/main'], repo));
});

test('an existing path is refused, never adopted', () => {
  const { repo, root } = fixture();
  const now = new Date('2026-11-17T18:32:08Z');
  const random = Buffer.from('00000000', 'hex');
  const crashed = add({ repo, prefix: 'creator', root, now, random });
  assert.throws(() => add({ repo, prefix: 'creator', root, now, random }), refused(3, `refusing to adopt existing scratch path ${crashed.path}`));
});

test('add starts from the freshly fetched base', () => {
  const { dir, seed, repo, root } = fixture();
  fs.writeFileSync(path.join(seed, 'README'), 'newer\n');
  sh(['-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-q', '-am', 'newer'], seed);
  sh(['push', '-q', path.join(dir, 'origin.git'), 'main'], seed);
  const created = add({ repo, prefix: 'creator', root });
  assert.equal(created.head, sh(['rev-parse', 'HEAD'], seed));
});

// Oracle: both returned worktree heads must equal the advanced bare-remote main SHA.
// The wrapper deterministically makes the old shared-ref fetch fail its expected-old check.
test('concurrent adds use isolated refs when a remote base moves during fetch', async () => {
  const { dir, seed, repo, root } = fixture();
  const expected = sh(['rev-parse', 'refs/remotes/origin/main'], repo);
  const shimDir = path.join(dir, 'shim');
  const raceDir = path.join(dir, 'race');
  fs.mkdirSync(shimDir);
  fs.mkdirSync(raceDir);
  fs.symlinkSync(process.execPath, path.join(shimDir, 'node'));
  const shim = path.join(shimDir, 'git');
  fs.writeFileSync(shim, `#!/usr/bin/env node
const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const args = process.argv.slice(2);
const realGit = process.env.SCRATCH_REAL_GIT;
const cwd = process.cwd();
const runGit = (argv) => spawnSync(realGit, argv, { cwd, encoding: 'utf8' });
const finish = (result) => {
  if (result.stdout) process.stdout.write(result.stdout);
  if (result.stderr) process.stderr.write(result.stderr);
  process.exit(result.status ?? 1);
};
if (args[0] !== 'fetch') finish(runGit(args));
const role = process.env.SCRATCH_FETCH_ROLE;
const raceDir = process.env.SCRATCH_RACE_DIR;
const marker = (name) => path.join(raceDir, name);
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const waitFor = async (name) => {
  const deadline = Date.now() + 5000;
  while (!fs.existsSync(marker(name)) && Date.now() < deadline) await sleep(5);
  if (!fs.existsSync(marker(name))) {
    process.stderr.write('timed out waiting for ' + name + '\\n');
    process.exit(2);
  }
};
(async () => {
  const lsRemote = runGit(['ls-remote', 'origin', 'refs/heads/main']);
  if (lsRemote.status !== 0) finish(lsRemote);
  const snapshot = lsRemote.stdout.split('\\t')[0];
  fs.writeFileSync(marker(role + '-arrived'), snapshot);
  const privateRefspec = args.some((arg) => arg.startsWith('+refs/heads/') && arg.includes(':refs/scratch-worktree/'));
  if (role === 'first') await waitFor('second-arrived');
  if (privateRefspec) finish(runGit(args));
  if (role === 'second') {
    const remote = runGit(['remote', 'get-url', 'origin']);
    if (remote.status !== 0) finish(remote);
    const fetched = runGit(['fetch', '-q', remote.stdout.trim(), '+refs/heads/main:refs/scratch-test/second']);
    if (fetched.status !== 0) finish(fetched);
    const updated = runGit(['update-ref', 'refs/remotes/origin/main', snapshot, process.env.SCRATCH_EXPECTED_BASE]);
    if (updated.status !== 0) finish(updated);
    runGit(['update-ref', '-d', 'refs/scratch-test/second']);
    fs.writeFileSync(marker('second-updated'), 'done');
    process.exit(0);
  }
  await waitFor('second-updated');
  finish(runGit(['update-ref', 'refs/remotes/origin/main', snapshot, process.env.SCRATCH_EXPECTED_BASE]));
})().catch((error) => {
  process.stderr.write(String(error) + '\\n');
  process.exit(1);
});
`);
  fs.chmodSync(shim, 0o755);

  const envFor = (role) => ({
    ...process.env,
    PATH: `${shimDir}${path.delimiter}${process.env.PATH}`,
    SCRATCH_REAL_GIT: spawnSync('which', ['git'], { encoding: 'utf8' }).stdout.trim(),
    SCRATCH_RACE_DIR: raceDir,
    SCRATCH_EXPECTED_BASE: expected,
    SCRATCH_FETCH_ROLE: role,
  });
  const args = ['add', '--repo', repo, '--prefix', 'concurrent', '--root', root];
  const first = startCli(args, envFor('first'));
  await waitForFile(path.join(raceDir, 'first-arrived'));

  fs.writeFileSync(path.join(seed, 'README'), 'advanced main\\n');
  sh(['add', 'README'], seed);
  sh(['-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-q', '-m', 'advance main'], seed);
  sh(['push', '-q', path.join(dir, 'origin.git'), 'main'], seed);
  const advanced = sh(['rev-parse', 'HEAD'], seed);

  const second = startCli(args, envFor('second'));
  const [firstResult, secondResult] = await Promise.all([first.result, second.result]);
  assert.equal(firstResult.status, 0, `${firstResult.stderr}; second=${secondResult.status}: ${secondResult.stderr}`);
  assert.equal(secondResult.status, 0, secondResult.stderr);
  const created = [JSON.parse(firstResult.stdout), JSON.parse(secondResult.stdout)];
  assert.notEqual(created[0].path, created[1].path);
  assert.deepEqual(created.map(({ head }) => head), [advanced, advanced]);
});

test('a base without a remote prefix is refused rather than silently stale (#12172)', () => {
  const { dir, seed, repo, root } = fixture();
  const local = sh(['rev-parse', 'main'], repo);
  fs.writeFileSync(path.join(seed, 'README'), 'newer\n');
  sh(['-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-q', '-am', 'newer'], seed);
  sh(['push', '-q', path.join(dir, 'origin.git'), 'main'], seed);
  assert.throws(() => add({ repo, prefix: 'creator', root, base: 'main' }), refused(2, 'pass origin/main'));
  assert.ok(!fs.existsSync(root) || fs.readdirSync(root).length === 0);
  // Opting out of the fetch keeps a local base usable, at the local ref.
  assert.equal(add({ repo, prefix: 'creator', root, base: 'main', fetch: false }).head, local);
});

test('a worktree add failure is reported, not masked', () => {
  const { repo, root } = fixture();
  assert.throws(() => add({ repo, prefix: 'creator', root, base: 'origin/no-such-branch' }), refused(4, 'git fetch'));
});

test('remove needs the owning token and a clean tree, and never forces', () => {
  const { repo, root } = fixture();
  const mine = add({ repo, prefix: 'creator', root });
  const theirs = add({ repo, prefix: 'creator', root });

  assert.throws(() => remove({ path: theirs.path, token: mine.token }), refused(3, 'belongs to another run'));

  fs.writeFileSync(path.join(mine.path, 'notes.txt'), 'unsaved work\n');
  assert.throws(() => remove({ path: mine.path, token: mine.token }), refused(3, 'uncommitted changes'));
  assert.ok(fs.existsSync(path.join(mine.path, 'notes.txt')));

  fs.rmSync(path.join(mine.path, 'notes.txt'));
  assert.deepEqual(remove({ path: mine.path, token: mine.token }), { removed: mine.path, head: mine.head });
  assert.ok(!fs.existsSync(mine.path));
  assert.ok(fs.existsSync(theirs.path));
});

test('blockingChanges excuses only the exact untracked fleet marker (#14309)', () => {
  assert.equal(blockingChanges('?? .fleet-session-id'), '');
  assert.equal(blockingChanges(''), '');
  // Any other state still blocks: another untracked file alongside the
  // marker, a modified tracked marker, or a marker below the root.
  assert.equal(blockingChanges('?? .fleet-session-id\n?? notes.txt'), '?? notes.txt');
  assert.equal(blockingChanges(' M .fleet-session-id'), ' M .fleet-session-id');
  assert.equal(blockingChanges('?? sub/.fleet-session-id'), '?? sub/.fleet-session-id');
});

test('remove succeeds when the only untracked file is the fleet session marker (#14309)', () => {
  const { repo, root } = fixture();
  const created = add({ repo, prefix: 'creator', root });
  // The fixture repo does not ignore the marker, matching openchamber,
  // opencode and darwin-nix in #14309.
  fs.writeFileSync(path.join(created.path, '.fleet-session-id'), 'ses_test\n');
  assert.deepEqual(remove({ path: created.path, token: created.token }), { removed: created.path, head: created.head });
  assert.ok(!fs.existsSync(created.path));
});

test('a fleet marker does not excuse any other untracked file (#14309)', () => {
  const { repo, root } = fixture();
  const created = add({ repo, prefix: 'creator', root });
  fs.writeFileSync(path.join(created.path, '.fleet-session-id'), 'ses_test\n');
  fs.writeFileSync(path.join(created.path, 'notes.txt'), 'unsaved work\n');
  assert.throws(() => remove({ path: created.path, token: created.token }), refused(3, 'uncommitted changes'));
  assert.ok(fs.existsSync(path.join(created.path, 'notes.txt')));
});

test('a worktree this helper did not create is never removed', () => {
  const { repo, root } = fixture();
  const foreign = path.join(root, 'creator-20261117-lane-b-3');
  fs.mkdirSync(root, { recursive: true });
  sh(['worktree', 'add', '--detach', '-q', foreign, 'origin/main'], repo);
  assert.throws(() => remove({ path: foreign, token: 'anything' }), refused(3, 'no scratch owner record'));
  assert.ok(fs.existsSync(foreign));
});

test('a missing --repo is a usage error naming the path, not a git ENOENT', () => {
  const { dir, root } = fixture();
  const missing = path.join(dir, 'no-such-checkout');
  assert.throws(() => add({ repo: missing, prefix: 'creator', root }), refused(2, `--repo ${missing} is not a directory`));
  assert.equal(fs.existsSync(root), false);
});

test('a quoted ~/ repo, root and path expand under HOME', () => {
  const { dir, repo } = fixture();
  const saved = process.env.HOME;
  process.env.HOME = dir;
  try {
    const made = add({ repo: `~/${path.basename(repo)}`, prefix: 'creator', root: '~/fleet' });
    assert.ok(made.path.startsWith(path.join(dir, 'fleet') + path.sep));
    const rel = path.relative(dir, made.path);
    assert.equal(remove({ path: `~/${rel}`, token: made.token }).removed, made.path);
  } finally {
    process.env.HOME = saved;
  }
});

test('the owner record does not dirty the tree', () => {
  const { repo, root } = fixture();
  const created = add({ repo, prefix: 'creator', root });
  assert.equal(sh(['status', '--porcelain', '--untracked-files=all'], created.path), '');
});

test('argument parsing rejects unknown commands and options', () => {
  assert.deepEqual(parseArgs(['add', '--repo', 'r', '--prefix', 'p', '--no-fetch']), {
    command: 'add',
    options: { repo: 'r', prefix: 'p', fetch: false }
  });
  assert.throws(() => parseArgs(['adopt']), refused(2, 'usage'));
  assert.throws(() => parseArgs(['add', '--force']), refused(2, '--force'));
  assert.throws(() => parseArgs(['remove', '--token']), refused(2, '--token'));
});

test('the CLI prints JSON and exits with the refusal code', () => {
  const { repo, root } = fixture();
  const run = (args) => spawnSync(process.execPath, [script, ...args], { encoding: 'utf8' });
  const added = run(['add', '--repo', repo, '--prefix', 'creator', '--root', root]);
  assert.equal(added.status, 0, added.stderr);
  const { path: created, token } = JSON.parse(added.stdout);
  const wrong = run(['remove', '--path', created, '--token', 'nope']);
  assert.equal(wrong.status, 3);
  assert.match(wrong.stderr, /belongs to another run/);
  const removed = run(['remove', '--path', created, '--token', token]);
  assert.equal(removed.status, 0, removed.stderr);
  assert.equal(JSON.parse(removed.stdout).removed, created);
});
