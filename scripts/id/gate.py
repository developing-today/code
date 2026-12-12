#!/usr/bin/env python3
"""Plan and record batches for the pkgs/id pre-merge gate (#12229).

Design record (issue #12229, "What to build" step 2):

- **Batch size.** Up to ``DEFAULT_BATCH_SIZE`` (5) ready pkgs/id PRs
  per batch. Small enough that a red batch bisects in a few runs,
  large enough that ten batches cover a week of id PRs.
- **What runs.** One command per batch: ``cargo check --workspace``
  for pkgs/id, then ``cargo test`` for the union of the crates the
  batch's PRs affect (per ``affected-crates.py``). Commands run
  inside pkgs/id's own nix dev shell (``nix develop`` of the
  candidate's pkgs/id flake, which wires the wayland/X11 system
  libraries); the fleet build shell lacks those libraries and made
  batch 1 infrastructure-red (#12229).
- **Red batch.** Bisected by halving (``find_culprits``): a subset
  that stays red is split until each red PR is isolated. Green
  sub-batches merge; a red PR leaves the batch and goes back to its
  author with the failing command from the log. Green PRs use GitHub's
  ``--merge`` strategy to preserve PR ancestry.
- **Switching it off.** ``ID_GATE_OFF=1`` in the environment, or
  ``enabled=False`` / ``--off`` here, plans no batches. Nightly CI
  is unchanged either way (issue decision D2's undo path).
- **The log.** One JSON object per evaluated batch, appended to a
  JSONL file: ``ts``, ``batch``, ``prs``, ``command``, ``result``.
  Acceptance criterion 2 of #12229 ("its log shows each batch's
  command and result") reads this file. Each record also names its
  verdict's place in the run toward ten consecutive green batches:
  ``probe`` marks bisect sub-evaluations (a probe is never a landed
  batch), and ``consecutive_green`` counts consecutive green landed
  batches including this record — ``0`` on a red landed batch,
  ``null`` on a probe. ``gate.py status`` reads the count back
  against the target of 10. A green root is recorded only after every
  merge succeeds with its tested head. Merge failures append a red record
  with ``tested_heads``, ``merged_prs`` (the successfully merged prefix),
  and ``failed_pr``; a partial landing never advances the green count.

Usage:
  python3 scripts/id/gate.py plan --prs 101,102,103 [--batch-size 5] [--off]
  python3 scripts/id/gate.py bisect --batch 101,102,103 --red 102
  python3 scripts/id/gate.py run --batch 1 --prs 12470
  python3 scripts/id/gate.py status [--file scripts/id/gate-log.jsonl]
  python3 scripts/id/gate.py log --file gate-log.jsonl --batch 1 \
      --prs 101,102 --command "cargo check --workspace" --result green
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shlex
import stat
import subprocess
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path
from typing import Callable, Iterable, Mapping, Sequence


DEFAULT_BATCH_SIZE = 5
GREEN_TARGET = 10
OFF_ENV = "ID_GATE_OFF"
MANIFEST = "pkgs/id/Cargo.toml"
REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_LOG_PATH = REPO_ROOT / "scripts/id/gate-log.jsonl"


def _validate_prs(prs: Sequence[int], *, allow_empty: bool = False) -> list[int]:
    """A batch names distinct, positive PR numbers — nothing else counts.

    An empty or duplicated batch must never advance (or reset) the
    consecutive-green streak, and a duplicated PR in ``run`` would be
    merged twice. ``bool`` is rejected even though it is an ``int``.
    """
    values = list(prs)
    if not values and not allow_empty:
        raise ValueError("a batch must contain at least one PR")
    for pr in values:
        if isinstance(pr, bool) or not isinstance(pr, int) or pr < 1:
            raise ValueError(f"PR numbers must be positive integers, got {pr!r}")
    if len(set(values)) != len(values):
        raise ValueError(f"PR numbers must be distinct, got {values!r}")
    return values


def _validate_batch(batch: int) -> int:
    if isinstance(batch, bool) or not isinstance(batch, int) or batch < 0:
        raise ValueError(f"batch must be a non-negative integer, got {batch!r}")
    return batch


def gate_enabled() -> bool:
    """The kill switch: ID_GATE_OFF set to anything but "" or "0"."""
    return os.environ.get(OFF_ENV, "") not in ("", "0")


def plan_batches(
    prs: Sequence[int],
    batch_size: int = DEFAULT_BATCH_SIZE,
    enabled: bool = True,
) -> list[list[int]]:
    """Split ready PRs into batches of at most ``batch_size``, in order."""
    values = _validate_prs(prs, allow_empty=True)
    if (
        isinstance(batch_size, bool)
        or not isinstance(batch_size, int)
        or batch_size < 1
    ):
        raise ValueError("batch_size must be at least 1")
    if not enabled or gate_enabled():
        return []
    return [values[i : i + batch_size] for i in range(0, len(values), batch_size)]


# Cargo package names: ASCII alphanumerics, '-' and '_', never starting
# with '-' (flag-shaped). Anything else arriving here came from the
# candidate tree's affected-crates.py stdout (or a caller mapping) and
# must never reach the shell string below (#23937).
_CRATE_NAME = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_-]*\Z")


def batch_command(prs: Sequence[int], affected: Mapping[int, Iterable[str]]) -> str:
    """The one command the gate runs for a batch (see design record).

    Crate names are interpolated into a shell command, so each one is
    validated against the cargo package-name charset and quoted: a
    selector emitting ``id-core; <cmd> #`` or a flag-shaped ``--all``
    is refused, never executed or reinterpreted as a cargo flag.
    """
    prs = _validate_prs(prs)
    seen: set[str] = set()
    for pr in prs:
        names = affected.get(pr, ())
        if isinstance(names, (str, bytes)):
            raise ValueError(f"affected crates for PR {pr} must be a list of names")
        for crate in names:
            if not isinstance(crate, str) or not _CRATE_NAME.match(crate):
                raise ValueError(
                    f"invalid crate name from affected-crates: {crate!r}"
                )
            seen.add(crate)
    crates = sorted(seen)
    command = f"cargo check --workspace --manifest-path {MANIFEST}"
    if crates:
        tested = " ".join(f"-p {shlex.quote(crate)}" for crate in crates)
        command += f" && cargo test --manifest-path {MANIFEST} {tested}"
    return command


def find_culprits(
    batch: Sequence[int], is_red: Callable[[list[int]], bool]
) -> list[int]:
    """Every PR in ``batch`` whose presence makes a run red.

    ``is_red(subset)`` evaluates a (sub)batch. The walk halves the
    batch, so a single red PR in a batch of n costs at most
    2*ceil(log2(n))+1 evaluations; a green batch costs one.
    """

    def walk(subset: list[int]) -> list[int]:
        if not is_red(subset):
            return []
        if len(subset) == 1:
            return subset
        mid = len(subset) // 2
        return walk(subset[:mid]) + walk(subset[mid:])

    return walk(list(batch))


def log_record(
    batch: int,
    prs: Sequence[int],
    command: str,
    result: str,
    *,
    probe: bool = False,
    consecutive_green: int | None = None,
    ts: str | None = None,
) -> dict[str, object]:
    """One batch-log entry: the batch, its command and its result.

    ``probe`` marks a bisect sub-evaluation: it is not a landed batch,
    so it never advances or resets the consecutive-green count and its
    ``consecutive_green`` stays ``None``. A landed (non-probe) green
    record carries the count of consecutive green landed batches
    including itself; a landed red record carries ``0``.
    """
    _validate_batch(batch)
    prs = _validate_prs(prs)
    if not isinstance(command, str) or not command.strip():
        raise ValueError("command must be a non-empty string")
    if not isinstance(probe, bool):
        raise ValueError(f"probe must be a boolean, got {probe!r}")
    if consecutive_green is not None and (
        isinstance(consecutive_green, bool)
        or not isinstance(consecutive_green, int)
        or consecutive_green < 0
    ):
        raise ValueError(
            "consecutive_green must be a non-negative integer, "
            f"got {consecutive_green!r}"
        )
    if result not in ("green", "red"):
        raise ValueError(f"result must be 'green' or 'red', got {result!r}")
    if probe and consecutive_green is not None:
        raise ValueError("a probe record carries no consecutive_green count")
    if not probe and consecutive_green is None:
        raise ValueError("a landed record must carry its consecutive_green count")
    return {
        "ts": ts or datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "batch": batch,
        "prs": list(prs),
        "command": command,
        "result": result,
        "probe": probe,
        "consecutive_green": consecutive_green,
    }


def consecutive_green(records: Sequence[Mapping[str, object]]) -> int:
    """Consecutive green landed batches at the end of ``records``.

    Bisect probes are skipped: only a whole batch landing green
    advances the count, and only a whole batch landing red resets it.
    Records written before this field existed carry no
    ``consecutive_green`` key and are read by ``result`` alone.
    """
    count = 0
    for record in records:
        _validate_record(record)
        if record.get("probe", False):
            continue
        count = count + 1 if record.get("result") == "green" else 0
    return count


def _validate_record(record: Mapping[str, object]) -> None:
    """Reject records whose verdict fields are not the recorded types.

    A string ``"false"`` probe is truthy in Python: without this check
    a red landed batch recorded that way would be skipped as a probe
    and the streak would survive it.
    """
    if not isinstance(record, Mapping):
        raise ValueError(f"log record must be an object, got {record!r}")
    if record.get("result") not in ("green", "red"):
        raise ValueError(
            f"log record result must be 'green' or 'red', got {record.get('result')!r}"
        )
    probe = record.get("probe", False)
    if not isinstance(probe, bool):
        raise ValueError(f"log record probe must be a boolean, got {probe!r}")
    if "prs" in record:
        prs = record["prs"]
        if not isinstance(prs, list):
            raise ValueError(f"log record prs must be a list, got {prs!r}")
        _validate_prs(prs)
    if "batch" in record:
        _validate_batch(record["batch"])  # type: ignore[arg-type]


def gate_status(records: Sequence[Mapping[str, object]]) -> dict[str, object]:
    """The criterion-2 reader: green count against the target of ten."""
    for record in records:
        _validate_record(record)
    landed = [r for r in records if not r.get("probe", False)]
    count = consecutive_green(records)
    return {
        "consecutive_green": count,
        "target": GREEN_TARGET,
        "batches": len(landed),
        "complete": count >= GREEN_TARGET,
    }


def append_batch_record(
    path: Path,
    batch: int,
    prs: Sequence[int],
    command: str,
    result: str,
    *,
    probe: bool = False,
    tested_heads: Mapping[int, str] | None = None,
    merged_prs: Sequence[int] | None = None,
    failed_pr: int | None = None,
) -> dict[str, object]:
    """Build one log record against the log so far and append it.

    The consecutive-green count is derived from the records already in
    the file, so the log itself always shows the count advancing.
    """
    prior = consecutive_green(read_log(path))
    count = None if probe else (prior + 1 if result == "green" else 0)
    record = log_record(
        batch, prs, command, result, probe=probe, consecutive_green=count
    )
    if tested_heads is not None:
        record["tested_heads"] = {str(pr): oid for pr, oid in tested_heads.items()}
    if merged_prs is not None:
        record["merged_prs"] = list(merged_prs)
    if failed_pr is not None:
        record["failed_pr"] = failed_pr
    append_log(path, record)
    return record


def _require_regular_file(path: Path, *, missing_ok: bool) -> bool:
    """True if ``path`` is a regular file; refuse FIFOs/directories.

    Opening a FIFO log blocks until a writer appears, hanging the
    gate instead of failing closed.
    """
    try:
        mode = path.stat().st_mode
    except FileNotFoundError:
        if missing_ok:
            return False
        raise ValueError(f"log file does not exist: {path}") from None
    if not stat.S_ISREG(mode):
        raise ValueError(f"log path is not a regular file: {path}")
    return True


def append_log(path: Path, record: Mapping[str, object]) -> None:
    _validate_record(record)
    path.parent.mkdir(parents=True, exist_ok=True)
    _require_regular_file(path, missing_ok=True)
    with path.open("a", encoding="utf-8") as handle:
        handle.write(json.dumps(record, sort_keys=True) + "\n")


def read_log(path: Path) -> list[dict[str, object]]:
    if not _require_regular_file(path, missing_ok=True):
        return []
    try:
        text = path.read_text(encoding="utf-8")
    except UnicodeDecodeError as exc:
        raise ValueError(f"log file is not valid UTF-8: {path}") from exc
    records: list[dict[str, object]] = []
    for lineno, line in enumerate(text.splitlines(), start=1):
        if not line.strip():
            continue
        try:
            record = json.loads(line)
        except json.JSONDecodeError as exc:
            raise ValueError(f"log line {lineno} is not valid JSON: {exc.msg}") from exc
        if not isinstance(record, dict):
            raise ValueError(f"log line {lineno} is not a JSON object")
        _validate_record(record)
        records.append(record)
    return records


def _operator_env() -> dict[str, str]:
    """Environment for operator-side git/gh/nix/selector subprocesses.

    Inherited GIT_* (GIT_DIR, GIT_WORK_TREE, GIT_INDEX_FILE,
    GIT_CONFIG_*) redirects git at another repo/index, GH_REPO/GH_HOST
    redirect gh pr view/merge at another repo/host, and LD_*/DYLD_*
    preloads ride into every operator tool. Empty/relative PATH
    entries resolve bare git/gh/nix from the cwd or a relative dir
    (a planted ./git); keep only absolute PATH entries (#24051).
    """
    env = {
        key: value
        for key, value in os.environ.items()
        if not key.startswith(("GIT_", "LD_", "DYLD_"))
        and key not in ("GH_REPO", "GH_HOST")
    }
    entries = [e for e in env.get("PATH", "").split(os.pathsep) if os.path.isabs(e)]
    env["PATH"] = os.pathsep.join(entries) if entries else os.defpath
    return env


def _run_git(args: list[str], *, cwd: Path | None = None, **_: object) -> str:
    result = subprocess.run(
        ["git", *args],
        cwd=cwd,
        env=_operator_env(),
        check=True,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    return result.stdout.strip()


def _run_gh(args: list[str], *, cwd: Path | None = None, **_: object) -> str:
    result = subprocess.run(
        ["gh", *args],
        cwd=cwd,
        env=_operator_env(),
        check=True,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    return result.stdout.strip()


def _run_devshell(command: str, *, cwd: Path | None = None, **_: object) -> int:
    """Run one batch command inside pkgs/id's own nix dev shell.

    Batch 1 (#12229) ran under ``fleet shell --build`` and died in the
    wayland-sys build script: that shell lacks the wayland client
    libraries. pkgs/id's flake wires them (``pkgs/id/nix-common.nix``),
    so the batch command — recorded verbatim in the gate log — runs
    unchanged, from the candidate root, inside ``nix develop`` of the
    candidate's pkgs/id. The manual re-evaluation of batch 1's candidate
    in exactly this shell is the green reference run.
    """
    root = cwd if cwd is not None else REPO_ROOT
    argv = [
        "nix",
        "--extra-experimental-features",
        "nix-command flakes",
        "develop",
        str(root / "pkgs" / "id"),
        "--command",
        "bash",
        "-c",
        command,
    ]
    result = subprocess.run(argv, cwd=root, env=_operator_env())
    return result.returncode


def run_batch(
    prs: Sequence[int],
    batch: int,
    *,
    affected: Mapping[int, Iterable[str]] | None = None,
    log_path: Path = DEFAULT_LOG_PATH,
    repo: Path = REPO_ROOT,
    git: Callable[..., str] = _run_git,
    shell: Callable[..., int] = _run_devshell,
    gh: Callable[..., str] = _run_gh,
) -> str:
    """Build and gate one ordered batch. Command seams make the driver unit-testable."""
    prs = _validate_prs(prs)
    _validate_batch(batch)
    if gate_enabled():
        return "off"
    git(["fetch", "origin", "main"], cwd=repo)
    affected_by_pr: dict[int, Iterable[str]] = dict(affected or {})
    # Snapshot once: bisect probes and landing must use the same tested heads.
    heads = {
        pr: json.loads(gh(["pr", "view", str(pr), "--json", "headRefOid"], cwd=repo))[
            "headRefOid"
        ]
        for pr in prs
    }

    def evaluate(subset: list[int], number: int) -> bool:
        # Each verdict is assembled from current main, never from a prior probe.
        with tempfile.TemporaryDirectory(prefix="id-gate-") as temp:
            candidate = Path(temp) / "candidate"
            git(
                ["worktree", "add", "--detach", str(candidate), "origin/main"], cwd=repo
            )
            try:
                for pr in subset:
                    oid = heads[pr]
                    git(["fetch", "origin", oid], cwd=candidate)
                    git(["merge", "--no-ff", "--no-edit", oid], cwd=candidate)
                    if pr not in affected_by_pr:
                        paths = git(
                            ["diff", "--name-only", f"origin/main...{oid}"], cwd=repo
                        )
                        # Trusted selector only (#23983, #24051): the
                        # candidate tree is merged PR code, so executing
                        # its affected-crates.py would run candidate
                        # code on the operator host, outside the dev
                        # shell, before batch_command ever validates
                        # its output. The operator working tree is not
                        # trusted either: its selector file may be
                        # symlinked or carry unmerged edits. Run the
                        # selector as merged on origin/main, materialized
                        # in the evaluation temp dir; a selector change
                        # takes effect only after it merges.
                        selector = Path(temp) / "affected-crates.py"
                        selector.write_text(
                            git(
                                [
                                    "show",
                                    "origin/main:scripts/id/affected-crates.py",
                                ],
                                cwd=repo,
                            )
                            + "\n",
                            encoding="utf-8",
                        )
                        selected = subprocess.run(
                            [sys.executable, "-I", str(selector), "-"],
                            cwd=repo,
                            env=_operator_env(),
                            input=paths,
                            text=True,
                            check=True,
                            stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE,
                        ).stdout.splitlines()
                        affected_by_pr[pr] = selected
                command = batch_command(subset, affected_by_pr)
                result = shell(command, cwd=candidate, prs=subset)
                verdict = result == 0
                # A green root is not a landed batch until every merge succeeds.
                # Red roots reset the streak; bisect probes never change it.
                if not verdict or subset != list(prs):
                    append_batch_record(
                        log_path,
                        number,
                        subset,
                        command,
                        "green" if verdict else "red",
                        probe=subset != list(prs),
                        tested_heads={pr: heads[pr] for pr in subset},
                    )
                return verdict
            finally:
                git(["worktree", "remove", "--force", str(candidate)], cwd=repo)

    root_red = False

    def is_red(subset: list[int]) -> bool:
        nonlocal root_red
        verdict = not evaluate(subset, batch)
        if subset == list(prs):
            root_red = verdict
        return verdict

    red = find_culprits(prs, is_red)
    # Preserve safety if a failure only appears from an interaction between
    # PRs and every proper subset happens to pass: leave the whole set open.
    if root_red and not red:
        red = list(prs)
    green = [pr for pr in prs if pr not in set(red)]

    # `gh pr merge --merge` creates the durable merge commit and marks each
    # source PR merged; each accepted PR is applied in the same order tested.
    merged: list[int] = []
    for pr in green:
        try:
            gh(
                ["pr", "merge", str(pr), "--merge", "--match-head-commit", heads[pr]],
                cwd=repo,
            )
        except subprocess.CalledProcessError:
            # GitHub may have accepted an earlier PR: record that prefix, but
            # never call a partially landed or head-changed batch green.
            append_batch_record(
                log_path,
                batch,
                prs,
                batch_command(prs, affected_by_pr),
                "red",
                tested_heads=heads,
                merged_prs=merged,
                failed_pr=pr,
            )
            raise
        merged.append(pr)
    if not red:
        append_batch_record(
            log_path,
            batch,
            prs,
            batch_command(prs, affected_by_pr),
            "green",
            tested_heads=heads,
            merged_prs=merged,
        )
    return "red" if red else "green"


_PR_TOKEN = re.compile(r"[1-9][0-9]*\Z")


def _prs(text: str, *, allow_empty: bool = False) -> list[int]:
    """Parse a comma-separated PR list strictly.

    ``int()`` alone accepts ``+102``, ``1_03``, ``-5``, ``0`` and
    non-ASCII digits, and silently dropping empty fields turns
    ``101,,102`` into a different batch than the operator typed.
    """
    if allow_empty and not text.strip():
        return []
    values: list[int] = []
    for part in text.split(","):
        token = part.strip()
        if not _PR_TOKEN.match(token):
            raise ValueError(f"invalid PR number: {part!r}")
        values.append(int(token))
    return _validate_prs(values, allow_empty=allow_empty)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    # The subcommand dest is "subcommand", not "command": the log
    # subcommand takes a --command option (the batch command to record),
    # and a dest of "command" would let that option overwrite the
    # subcommand name itself, so `gate.py log ...` would silently do
    # nothing. (That was the pre-existing behaviour of the log CLI.)
    sub = parser.add_subparsers(dest="subcommand", required=True)

    plan = sub.add_parser("plan", help="plan batches for ready PRs")
    plan.add_argument("--prs", required=True, help="comma-separated PR numbers")
    plan.add_argument("--batch-size", type=int, default=DEFAULT_BATCH_SIZE)
    plan.add_argument("--off", action="store_true", help="kill switch: plan nothing")

    bisect = sub.add_parser("bisect", help="isolate the red PRs in a red batch")
    bisect.add_argument("--batch", required=True, help="comma-separated PR numbers")
    bisect.add_argument("--red", required=True, help="comma-separated red PR numbers")

    log = sub.add_parser("log", help="append one batch result to the gate log")
    log.add_argument("--file", required=True)
    log.add_argument("--batch", type=int, required=True)
    log.add_argument("--prs", required=True, help="comma-separated PR numbers")
    log.add_argument("--command", required=True)
    log.add_argument("--result", required=True, choices=("green", "red"))
    log.add_argument(
        "--probe",
        action="store_true",
        help="bisect sub-evaluation: never a landed batch, no count",
    )

    status = sub.add_parser(
        "status", help="report the consecutive-green count toward ten"
    )
    status.add_argument(
        "--file", default=str(DEFAULT_LOG_PATH), help="JSONL batch log path"
    )

    run = sub.add_parser("run", help="assemble, test, and merge one planned batch")
    run.add_argument("--batch", type=int, required=True)
    run.add_argument(
        "--prs", required=True, help="comma-separated PR numbers, in merge order"
    )
    run.add_argument(
        "--log", default=str(DEFAULT_LOG_PATH), help="JSONL batch log path"
    )

    args = parser.parse_args(argv)
    try:
        return _dispatch(args)
    except ValueError as exc:
        print(f"gate.py: error: {exc}", file=sys.stderr)
        return 2


def _dispatch(args: argparse.Namespace) -> int:
    if args.subcommand == "run":
        result = run_batch(_prs(args.prs), args.batch, log_path=Path(args.log))
        print(
            json.dumps({"batch": args.batch, "prs": _prs(args.prs), "result": result})
        )
    elif args.subcommand == "plan":
        batches = plan_batches(
            _prs(args.prs), batch_size=args.batch_size, enabled=not args.off
        )
        print(json.dumps({"batches": batches}))
    elif args.subcommand == "bisect":
        red = set(_prs(args.red, allow_empty=True))
        culprits = find_culprits(
            _prs(args.batch), lambda subset: any(pr in red for pr in subset)
        )
        print(json.dumps({"culprits": culprits}))
    elif args.subcommand == "log":
        append_batch_record(
            Path(args.file),
            args.batch,
            _prs(args.prs),
            args.command,
            args.result,
            probe=args.probe,
        )
    elif args.subcommand == "status":
        print(json.dumps(gate_status(read_log(Path(args.file)))))
    return 0


if __name__ == "__main__":
    sys.exit(main())
