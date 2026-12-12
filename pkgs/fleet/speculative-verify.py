#!/usr/bin/env python3
"""speculative-verify.py: advisory pre-warmed checks for a claimed task (#21057).

Command-line contract: long options must be spelled in full. Abbreviated
options are rejected before checks run or files and locks are created.

A prototype of the speculative verification stage designed in code#21057.
Once a lane has a worktree at a known HEAD, it can start the task's
deterministic, read-only checks in parallel with the agent's own work.
This script runs those checks and records the result under a key that binds
four things:

    (commit sha, tree hash, toolchain identity, check set)

The tree hash covers the working tree as it is on disk, uncommitted and
untracked-but-not-ignored files included. It is computed through a
throwaway index file, so the lane's own index is never touched. Any write,
any new commit, a different toolchain, or a different check set changes the
key, and a lookup under the new key finds nothing. The design calls this
failing closed.

A result is never authoritative. Every record carries "authoritative": false,
and `lookup` can only answer "likely green", "likely red" or "absent". A
final gate must always rerun the checks on the exact final tree, and `gate`
does exactly that while ignoring the cache. This script never closes an
issue, merges, deploys, writes to the queue or touches the network.

Option parsing is strict: abbreviated long options are refused
(`allow_abbrev=False` on the root parser and every subparser), so a
typoed or unaccounted flag fails as a usage error before any
subprocess, file write or lock action.

Verbs
    run     --worktree DIR --check CMD [--check CMD ...] [--toolchain CMD ...]
            [--budget SECONDS] [--slots N] [--lock-dir DIR]
            Runs the checks now and records the result if the key did not move
            while they ran. A run that goes over its budget is cancelled and
            recorded as cancelled, never as green. When all N concurrency slots
            are taken, the run is refused (exit 3), not queued.
    lookup  --worktree DIR --check CMD ... [--toolchain CMD ...]
            Prints the record for the current key, or {"verdict": "absent"}.
    gate    --worktree DIR --check CMD ... [--toolchain CMD ...]
            The final gate. It reruns the checks on the current tree, ignores
            any speculative record, and exits non-zero if any check fails.

Results live under <git-dir>/fleet-speculative/, one JSON file per key,
never in the queue store. That is the issue's default until the design is
adopted. The checks run with FLEET_SPECULATIVE=1 in their environment, so a
check can tell that it is running speculatively.

Exit codes: 0 ok, 1 a gate check failed, 2 usage or git error,
3 refused (no free slot).
"""

from __future__ import annotations

import argparse
import fcntl
import hashlib
import json
import os
import signal
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from dataclasses import asdict, dataclass

RESULT_DIR = "fleet-speculative"
SCHEMA = "fleet.speculative-verify/1"


class GitError(RuntimeError):
    pass


def _git(worktree: str, *args: str, env: dict | None = None) -> str:
    proc = subprocess.run(
        ["git", "-C", worktree, *args],
        capture_output=True,
        text=True,
        env=env,
        check=False,
    )
    if proc.returncode != 0:
        raise GitError(f"git {' '.join(args)}: {proc.stderr.strip()}")
    return proc.stdout.strip()


def git_dir(worktree: str) -> str:
    return os.path.abspath(
        os.path.join(worktree, _git(worktree, "rev-parse", "--git-dir"))
    )


def working_tree_hash(worktree: str) -> str:
    """Tree hash of the working tree as on disk, without touching the index.

    A temporary index is seeded from HEAD, then every non-ignored path,
    untracked files included, is staged into it, and the result is written
    as a tree. The lane's real index file is never read or written. The
    worktree may be a subdirectory; the hash always covers the whole tree.
    """
    with tempfile.TemporaryDirectory(prefix="fleet-spec-idx-") as tmp:
        env = dict(os.environ)
        env["GIT_INDEX_FILE"] = os.path.join(tmp, "index")
        _git(worktree, "read-tree", "HEAD", env=env)
        # ":/" is the top of the working tree, so a worktree argument that
        # is a subdirectory (pkgs/fleet) still hashes the whole tree.
        _git(worktree, "add", "-A", "--", ":/", env=env)
        return _git(worktree, "write-tree", env=env)


def toolchain_identity(cmds: list[str], worktree: str) -> str:
    """Hash of each toolchain command's output, for example `rustc --version`.

    A command that fails is part of the identity too, with its exit code,
    so a missing toolchain cannot collide with a present one.
    """
    h = hashlib.sha256()
    for cmd in cmds:
        proc = subprocess.run(
            cmd,
            shell=True,
            cwd=worktree,
            capture_output=True,
            text=True,
            check=False,
        )
        h.update(cmd.encode() + b"\0")
        h.update(f"{proc.returncode}\0{proc.stdout}\0{proc.stderr}\0".encode())
    return h.hexdigest()


def check_set_hash(checks: list[str]) -> str:
    return hashlib.sha256(json.dumps(checks).encode()).hexdigest()


@dataclass(frozen=True)
class Key:
    commit: str
    tree: str
    toolchain: str
    checks: str

    def digest(self) -> str:
        return hashlib.sha256(
            json.dumps(asdict(self), sort_keys=True).encode()
        ).hexdigest()


def current_key(worktree: str, checks: list[str], toolchain: list[str]) -> Key:
    return Key(
        commit=_git(worktree, "rev-parse", "HEAD"),
        tree=working_tree_hash(worktree),
        toolchain=toolchain_identity(toolchain, worktree),
        checks=check_set_hash(checks),
    )


def _result_path(worktree: str, key: Key) -> str:
    return os.path.join(git_dir(worktree), RESULT_DIR, key.digest() + ".json")


@contextmanager
def slot(lock_dir: str, slots: int):
    """Take one of `slots` non-blocking flock slots, or yield None if all are held."""
    os.makedirs(lock_dir, exist_ok=True)
    held = None
    for i in range(max(slots, 1)):
        f = open(os.path.join(lock_dir, f"slot-{i}.lock"), "w")  # noqa: SIM115 -- held past this loop
        try:
            fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            f.close()
            continue
        held = f
        break
    try:
        yield held
    finally:
        if held is not None:
            fcntl.flock(held, fcntl.LOCK_UN)
            held.close()


def _run_check(cmd: str, worktree: str, deadline: float) -> dict:
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        return {"check": cmd, "status": "cancelled", "exit": None, "seconds": 0.0}
    env = dict(os.environ)
    env["FLEET_SPECULATIVE"] = "1"
    start = time.monotonic()
    proc = subprocess.Popen(
        cmd,
        shell=True,
        cwd=worktree,
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    try:
        code = proc.wait(timeout=remaining)
    except subprocess.TimeoutExpired:
        # Over budget: kill the whole process group. The result is
        # cancelled, never green.
        os.killpg(proc.pid, signal.SIGKILL)
        proc.wait()
        return {
            "check": cmd,
            "status": "cancelled",
            "exit": None,
            "seconds": round(time.monotonic() - start, 3),
        }
    return {
        "check": cmd,
        "status": "pass" if code == 0 else "fail",
        "exit": code,
        "seconds": round(time.monotonic() - start, 3),
    }


def run_checks(worktree: str, checks: list[str], budget: float) -> list[dict]:
    deadline = time.monotonic() + budget
    return [_run_check(c, worktree, deadline) for c in checks]


def verdict_of(results: list[dict]) -> str:
    statuses = {r["status"] for r in results}
    if "cancelled" in statuses:
        return "cancelled"
    if "fail" in statuses:
        return "likely red"
    return "likely green"


def cmd_run(a: argparse.Namespace) -> int:
    lock_dir = a.lock_dir or os.path.join(git_dir(a.worktree), RESULT_DIR, "slots")
    with slot(lock_dir, a.slots) as held:
        if held is None:
            print(json.dumps({"verdict": "refused", "reason": "no free slot"}))
            return 3
        before = current_key(a.worktree, a.check, a.toolchain)
        started = time.time()
        results = run_checks(a.worktree, a.check, a.budget)
        after = current_key(a.worktree, a.check, a.toolchain)
        if after != before:
            # The tree moved under the checks: what they saw is no
            # tree anyone will ask about. Record nothing.
            print(
                json.dumps({"verdict": "discarded", "reason": "key moved during run"})
            )
            return 0
        record = {
            "schema": SCHEMA,
            "authoritative": False,
            "key": asdict(before),
            "verdict": verdict_of(results),
            "results": results,
            "started": started,
            "seconds": round(time.time() - started, 3),
        }
        path = _result_path(a.worktree, before)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        tmp = path + ".tmp"
        with open(tmp, "w") as f:
            json.dump(record, f, sort_keys=True)
        os.replace(tmp, path)
        print(json.dumps(record, sort_keys=True))
        return 0


def lookup(worktree: str, checks: list[str], toolchain: list[str]) -> dict:
    key = current_key(worktree, checks, toolchain)
    try:
        with open(_result_path(worktree, key)) as f:
            record = json.load(f)
    except (FileNotFoundError, json.JSONDecodeError):
        return {"verdict": "absent", "authoritative": False}
    if record.get("key") != asdict(key) or record.get("schema") != SCHEMA:
        return {"verdict": "absent", "authoritative": False}
    record["authoritative"] = False
    return record


def cmd_lookup(a: argparse.Namespace) -> int:
    print(json.dumps(lookup(a.worktree, a.check, a.toolchain), sort_keys=True))
    return 0


def cmd_gate(a: argparse.Namespace) -> int:
    key = current_key(a.worktree, a.check, a.toolchain)
    results = run_checks(a.worktree, a.check, a.budget)
    ok = all(r["status"] == "pass" for r in results)
    print(
        json.dumps(
            {"gate": "pass" if ok else "fail", "key": asdict(key), "results": results},
            sort_keys=True,
        )
    )
    return 0 if ok else 1


def parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        description=__doc__.split("\n")[0], allow_abbrev=False
    )
    sub = p.add_subparsers(dest="verb", required=True)
    for name, fn in (("run", cmd_run), ("lookup", cmd_lookup), ("gate", cmd_gate)):
        s = sub.add_parser(name, allow_abbrev=False)
        s.set_defaults(fn=fn)
        s.add_argument("--worktree", required=True)
        s.add_argument("--check", action="append", required=True)
        s.add_argument("--toolchain", action="append", default=[])
        s.add_argument("--budget", type=float, default=600.0)
        if name == "run":
            s.add_argument("--slots", type=int, default=2)
            s.add_argument("--lock-dir", default=None)
    return p


def main(argv: list[str] | None = None) -> int:
    a = parser().parse_args(argv)
    try:
        return a.fn(a)
    except GitError as e:
        print(json.dumps({"error": str(e)}), file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
