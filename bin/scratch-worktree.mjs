#!/usr/bin/env node
// Per-run scratch worktrees for scheduled fleet tasks (#11348).
//
// The improvement-issue-creator briefs built their scratch path from the
// date and a per-day counter, guarded it with `test -d … || worktree add`,
// and cleaned up with `git worktree remove --force`. A crashed run left its
// tree behind; the next run computing the same counter adopted it (skipping
// fetch and base checks) and then force-removed a tree it never created.
//
// This helper replaces that shape:
//
//   add     names the path with a per-run unique id (UTC timestamp plus
//           random suffix), refuses loudly if the path already exists,
//           fetches the base (which must name a remote, such as
//           origin/main, unless --no-fetch is given), runs `git worktree add` without masking its
//           exit status, and records an owner token in the worktree's own
//           git dir (so the tree stays clean). The fetch and the add run
//           under a per-checkout lock: git enumerates every worktree's
//           admin files during both, and a sibling add creating its admin
//           directory at that moment is read half-written and fails the
//           operation (#25850).
//   remove  removes a scratch worktree only when the caller presents the
//           token `add` printed and the tree is clean; never --force. It
//           prints what it removed. A tree whose only untracked file is
//           the fleet-owned `.fleet-session-id` marker counts as clean
//           (#14309): the fleet writes that marker into session
//           worktrees, and repos that do not ignore it would otherwise
//           make every scratch tree unremovable by this tool.
//
// Usage:
//   node bin/scratch-worktree.mjs add --repo <checkout> --prefix <name>
//        [--root <dir>] [--base origin/main] [--no-fetch]
//     prints JSON {"path": …, "token": …, "base": …, "head": …}
//   node bin/scratch-worktree.mjs remove --path <worktree> --token <token>
//
// Exit codes: 0 ok, 2 usage, 3 refused (path exists, wrong owner, dirty),
// 4 git failed.

import { spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { expandTilde, homePath } from './home-dir.mjs';

export const OWNER_FILE = 'scratch-worktree-owner';

export class ScratchError extends Error {
  constructor(code, message) {
    super(message);
    this.code = code;
  }
}

const git = (args, cwd) => {
  const result = spawnSync('git', args, { cwd, encoding: 'utf8' });
  if (result.error) throw new ScratchError(4, `git ${args.join(' ')}: ${result.error.message}`);
  if (result.status !== 0) {
    throw new ScratchError(
      4,
      `git ${args.join(' ')} exited ${result.status}: ${(result.stderr || result.stdout).trim()}`
    );
  }
  return result.stdout.trim();
};

// A prefix names the task, not the run: plain path-segment characters only.
export const validatePrefix = (prefix) => {
  if (typeof prefix !== 'string' || !/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(prefix)) {
    throw new ScratchError(2, `--prefix "${prefix}" must be letters, digits, '.', '_' or '-'`);
  }
  return prefix;
};

export const runId = (now = new Date(), random = randomBytes(4)) => {
  const stamp = now.toISOString().replace(/[-:]/g, '').replace(/\.\d+Z$/, 'Z');
  return `${stamp}-${random.toString('hex')}`;
};

export const scratchPath = (root, prefix, id) => path.join(root, `${validatePrefix(prefix)}-${id}`);

// Fetch into a per-run private ref, never the shared remote-tracking ref
// (#23373): concurrent adds fetching `origin main` raced on updating
// refs/remotes/origin/main and one died with "cannot lock ref". A private
// ref per run has no contender, and the fetched value is exactly the base
// the worktree is created from, even if origin/main moves meanwhile.
// Fetching by remote NAME would still opportunistically update
// refs/remotes/origin/main (verified), reintroducing the race, so the
// fetch goes to the remote's URL with --no-write-fetch-head: the only ref
// written is the private one.
export const fetchRef = (id) => `refs/scratch-worktree/${id}`;
export const fetchRefspec = (branch, id) =>
  `+${branch === 'HEAD' ? 'HEAD' : `refs/heads/${branch}`}:${fetchRef(id)}`;

const ownerFile = (worktree) => {
  const gitDir = git(['rev-parse', '--absolute-git-dir'], worktree);
  return path.join(gitDir, OWNER_FILE);
};

// Serialize the worktree-admin critical section per checkout (#25850).
// `git worktree add` creates .git/worktrees/<name>/ non-atomically, and
// both `git worktree add` and `git fetch` enumerate the existing
// worktrees' admin files: a sibling add in flight is observed half-made
// and the operation dies — "failed to read .git/worktrees/…/commondir:
// Success" from add, "bad object worktrees/…/HEAD" from fetch. The
// private fetch ref (#23373) removed the ref contention; this lock
// removes the admin-directory contention by holding one add (or the
// remove step) at a time per checkout. The lock is a file in the common
// git dir, taken with O_EXCL; a holder lives only for one fetch+add, so
// a lock older than LOCK_STALE_MS belongs to a crashed holder and is
// broken rather than waited on forever.
export const ADD_LOCK_FILE = 'scratch-worktree-add.lock';
const LOCK_STALE_MS = 10 * 60 * 1000;
const LOCK_TIMEOUT_MS = 5 * 60 * 1000;
const LOCK_POLL_MS = 25;

const sleepSync = (ms) => {
  // Synchronous sleep for the lock poll; Atomics.wait is permitted on
  // Node's main thread (unlike browsers).
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
};

export const addLockPath = (repo) =>
  path.join(git(['rev-parse', '--path-format=absolute', '--git-common-dir'], repo), ADD_LOCK_FILE);

export const withAddLock = (repo, fn) => {
  const lockPath = addLockPath(repo);
  const deadline = Date.now() + LOCK_TIMEOUT_MS;
  let fd;
  for (;;) {
    try {
      fd = fs.openSync(lockPath, 'wx');
      break;
    } catch (err) {
      if (err.code !== 'EEXIST') throw err;
      let stale = false;
      try {
        stale = Date.now() - fs.statSync(lockPath).mtimeMs > LOCK_STALE_MS;
      } catch {
        continue; // The holder released between open and stat; retry now.
      }
      if (stale) {
        try {
          fs.unlinkSync(lockPath);
        } catch {
          // Another waiter broke it first; the retry takes the lock.
        }
        continue;
      }
      if (Date.now() > deadline) {
        throw new ScratchError(4, `timed out waiting for the scratch worktree lock ${lockPath}`);
      }
      sleepSync(LOCK_POLL_MS);
    }
  }
  try {
    fs.writeFileSync(fd, `${process.pid}\n`);
    return fn();
  } finally {
    fs.closeSync(fd);
    try {
      fs.unlinkSync(lockPath);
    } catch {
      // Already gone (broken as stale by a waiter after a very long add).
    }
  }
};

export const add = ({ repo, prefix, root, base = 'origin/main', fetch = true, now, random }) => {
  if (!repo) throw new ScratchError(2, '--repo is required');
  validatePrefix(prefix);
  // A quoted `~/…` reaches us unexpanded, and a missing checkout otherwise
  // surfaces as Node's "spawnSync git ENOENT", which reads like git is gone.
  repo = expandTilde(repo, process.env, 'scratch-worktree --repo');
  if (!fs.existsSync(repo) || !fs.statSync(repo).isDirectory()) {
    throw new ScratchError(2, `--repo ${repo} is not a directory`);
  }
  const scratchRoot =
    root !== undefined
      ? expandTilde(root, process.env, 'scratch-worktree --root')
      : homePath(process.env, 'scratch-worktree (default --root)', 'git', 'fleet');
  const id = runId(now, random);
  const target = scratchPath(scratchRoot, prefix, id);
  if (fs.existsSync(target)) {
    throw new ScratchError(3, `refusing to adopt existing scratch path ${target}`);
  }
  let remoteUrl;
  let fetchBranch;
  if (fetch) {
    // Only a remote-qualified base can be fetched. A bare branch name such
    // as `main` would otherwise skip the fetch and branch from a stale local
    // ref while the output still looks fresh (#12172), so it is refused
    // unless the caller opts out of fetching with --no-fetch.
    const slash = base.indexOf('/');
    if (slash <= 0) {
      throw new ScratchError(
        2,
        `--base ${base} has no remote prefix, so it cannot be fetched; pass origin/${base.replace(/^\/+/, '')} (or --no-fetch to use the local ref)`,
      );
    }
    remoteUrl = git(['remote', 'get-url', base.slice(0, slash)], repo);
    fetchBranch = base.slice(slash + 1);
  }
  try {
    // Fetch and add are one critical section (#25850): a fetch running
    // alongside a sibling's in-flight add fails on the half-created
    // worktree just as an add does, so the lock covers both.
    return withAddLock(repo, () => {
      if (fetch) {
        git(
          ['fetch', '-q', '--no-write-fetch-head', remoteUrl, fetchRefspec(fetchBranch, id)],
          repo,
        );
      }
      const baseSha = git(
        ['rev-parse', '--verify', `${fetch ? fetchRef(id) : base}^{commit}`],
        repo,
      );
      fs.mkdirSync(scratchRoot, { recursive: true });
      git(['worktree', 'add', '--detach', '-q', target, baseSha], repo);
      return finishAdd(target, base, baseSha);
    });
  } finally {
    if (fetch) {
      // The worktree pins the commit; the private ref has served its purpose.
      spawnSync('git', ['update-ref', '-d', fetchRef(id)], { cwd: repo, encoding: 'utf8' });
    }
  }
};

const finishAdd = (target, base, baseSha) => {
  const head = git(['rev-parse', 'HEAD'], target);
  if (head !== baseSha) {
    throw new ScratchError(4, `worktree ${target} is at ${head}, expected ${base} ${baseSha}`);
  }
  const token = randomBytes(16).toString('hex');
  fs.writeFileSync(ownerFile(target), `${token}\n`, { mode: 0o600 });
  return { path: target, token, base, head };
};

// The fleet session marker: written by the fleet into the worktree a
// session runs in, never part of the tree's own work. Only the exact
// untracked root entry is excused — a tracked or modified marker, a
// marker in a subdirectory, or any other untracked file still blocks
// removal (#14309).
export const FLEET_SESSION_MARKER = '.fleet-session-id';

export const blockingChanges = (status) =>
  status
    .split('\n')
    .filter((line) => line !== '' && line !== `?? ${FLEET_SESSION_MARKER}`)
    .join('\n');

export const remove = ({ path: target, token }) => {
  if (!target) throw new ScratchError(2, '--path is required');
  if (!token) throw new ScratchError(2, '--token is required');
  target = expandTilde(target, process.env, 'scratch-worktree --path');
  if (!fs.existsSync(target)) throw new ScratchError(3, `no worktree at ${target}`);
  let recorded;
  try {
    recorded = fs.readFileSync(ownerFile(target), 'utf8').trim();
  } catch {
    throw new ScratchError(3, `refusing to remove ${target}: it has no scratch owner record, so this run did not create it`);
  }
  if (recorded !== token) {
    throw new ScratchError(3, `refusing to remove ${target}: it belongs to another run`);
  }
  const status = blockingChanges(git(['status', '--porcelain', '--untracked-files=all'], target));
  if (status !== '') {
    throw new ScratchError(3, `refusing to remove ${target}: it has uncommitted changes:\n${status}`);
  }
  const markerPath = path.join(target, FLEET_SESSION_MARKER);
  const markerTracked = git(['ls-files', '--', FLEET_SESSION_MARKER], target) !== '';
  if (!markerTracked) {
    try {
      const marker = fs.lstatSync(markerPath);
      if (marker.isFile() || marker.isSymbolicLink()) fs.unlinkSync(markerPath);
    } catch (error) {
      if (error.code !== 'ENOENT') throw error;
    }
  }
  const head = git(['rev-parse', 'HEAD'], target);
  // The remove rewrites the checkout's worktree admin set; hold the same
  // lock so it cannot land inside a sibling add's critical section
  // (#25850).
  withAddLock(target, () => git(['worktree', 'remove', target], target));
  return { removed: target, head };
};

export const parseArgs = (argv) => {
  const [command, ...rest] = argv;
  const options = {};
  for (let i = 0; i < rest.length; i += 1) {
    const flag = rest[i];
    if (flag === '--no-fetch') {
      options.fetch = false;
      continue;
    }
    const match = /^--(repo|prefix|root|base|path|token)$/.exec(flag);
    if (!match || i + 1 >= rest.length) throw new ScratchError(2, `unknown or incomplete option ${flag}`);
    options[match[1]] = rest[i + 1];
    i += 1;
  }
  if (command !== 'add' && command !== 'remove') {
    throw new ScratchError(2, 'usage: scratch-worktree.mjs add|remove [options]');
  }
  return { command, options };
};

export const main = (argv) => {
  try {
    const { command, options } = parseArgs(argv);
    const result = command === 'add' ? add(options) : remove(options);
    process.stdout.write(`${JSON.stringify(result)}\n`);
    return 0;
  } catch (err) {
    process.stderr.write(`scratch-worktree: ${err.message}\n`);
    return err instanceof ScratchError ? err.code : 4;
  }
};

if (process.argv[1] && fileURLToPath(import.meta.url) === fs.realpathSync(process.argv[1])) {
  process.exitCode = main(process.argv.slice(2));
}
