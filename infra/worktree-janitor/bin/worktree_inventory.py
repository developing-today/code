#!/usr/bin/env python3
"""Whole-machine worktree + data-store inventory (companion to the
worktree janitor, code issue #6884; inventory ordered 2026-12-24 after
repeated disk-full archaeology passes).

The janitor (bin/worktree_janitor.py) only ever sees ~/git/fleet. This
tool answers the question the janitor cannot: "what is actually on
this machine, where, how big, and what is safe to reap?" It is
REPORT-ONLY: it never deletes, moves, commits, or pushes anything.
Its per-worktree verdicts mirror the janitor's provably-safe gate
(2026-11-10/11 cleanup pass, recorded on #6884) so a removal pass —
the janitor's own --apply under the fleet root, or a supervised pass
elsewhere — can consume the JSON index directly:

  safe_remove        clean (incl. untracked), HEAD an ancestor of
                     origin/main, zero commits absent from every
                     origin ref, no live process cwd inside, last
                     commit and tree mtime both >= 4h old
  prune_registration the registration's path is already gone
  keep_dirty         uncommitted changes (count recorded)
  keep_unpushed      clean, but commits absent from every origin ref
  keep_unmerged      clean, HEAD not an ancestor of origin/main
  keep_active        younger than the 4h age gate
  keep_live          a live process has its cwd inside
  primary            a primary checkout (never a removal candidate)

Command line (operator-script contract, #3352): the whole command
line is declared below and parsed strictly by argparse before any
filesystem or subprocess work; anything unaccounted for is a usage
error with a non-zero exit.

Discovery: every directory holding a `.git` dir (a primary) or a
`.git` file (a worktree) under the scan roots is found; worktrees are
then enumerated authoritatively from each primary's
`git worktree list --porcelain`, so nested lane forests resolve to
their owning primary instead of double-counting.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import subprocess
import sys
import time
from dataclasses import dataclass, field

MIN_AGE_SECONDS = 4 * 3600  # the janitor's age gate (Drew, 2026-11-07)
HEAVY_DIRS = {".git", "target", "node_modules"}
MTIME_WALK_FILE_CAP = 20000
# Directories the discovery walk never descends into: app state and
# caches cannot hold primaries, and walking them costs minutes.
DISCOVERY_PRUNE = {
    ".cache",
    ".config",
    ".mozilla",
    ".nix-defexpr",
    ".npm",
    ".bun",
    ".rustup",
    ".cargo",
    ".local",
    ".vscode",
    ".zed",
    "snap",
}
# Extra roots scanned in addition to $HOME (depth-limited there):
# the opencode per-session worktree forest lives under .local, which
# the home walk prunes.
EXTRA_ROOTS = [".local/share/opencode/worktree"]


@dataclass
class WorktreeRow:
    path: str
    primary: str
    branch: str | None = None
    head: str = ""
    is_primary: bool = False
    locked: bool = False
    prunable: bool = False
    dirty_files: int = 0
    commits_not_on_origin: int = 0
    head_ancestor_of_origin_main: bool = False
    live_cwd: bool = False
    last_commit_epoch: int = 0
    newest_mtime_epoch: int = 0
    size_bytes: int = 0
    verdict: str = ""
    verdict_reasons: list[str] = field(default_factory=list)


@dataclass
class StoreRow:
    path: str
    size_bytes: int = 0
    newest_mtime_epoch: int = 0
    store_class: str = "other"
    note: str = ""


def run(
    cmd: list[str], cwd: str | None = None, timeout: int = 120
) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, timeout=timeout)


def run_git(
    args: list[str], cwd: str | None = None, timeout: int = 120
) -> subprocess.CompletedProcess:
    return run(["git", *args], cwd=cwd, timeout=timeout)


def du_bytes(path: str, timeout: int = 1800) -> int:
    """Allocated bytes (du -s -B1): the number that matters when the
    question is freed disk, and the cargo janitor's convention."""
    try:
        out = run(["du", "-s", "-B1", "--", path], timeout=timeout)
        if out.returncode == 0 and out.stdout.split():
            return int(out.stdout.split()[0])
    except Exception:
        pass
    return 0


def newest_mtime(root: str, young_epoch: int = 0) -> int:
    """Newest file mtime under root, janitor-style capped walk."""
    newest = 0
    seen = 0
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in HEAVY_DIRS]
        for name in filenames:
            seen += 1
            if seen > MTIME_WALK_FILE_CAP:
                return int(time.time())
            try:
                mt = int(os.stat(os.path.join(dirpath, name)).st_mtime)
            except OSError:
                continue
            if mt > young_epoch:
                return mt
            newest = max(newest, mt)
    try:
        newest = max(newest, int(os.stat(root).st_mtime))
    except OSError:
        pass
    return newest


def live_cwd_paths() -> set[str]:
    paths: set[str] = set()
    try:
        pids = [p for p in os.listdir("/proc") if p.isdigit()]
    except OSError:
        return paths
    for pid in pids:
        try:
            paths.add(os.path.realpath(os.readlink(os.path.join("/proc", pid, "cwd"))))
        except OSError:
            continue
    return paths


def primary_from_gitfile(dotgit_file: str) -> str | None:
    try:
        with open(dotgit_file) as fh:
            first = fh.readline().strip()
    except OSError:
        return None
    if not first.startswith("gitdir:"):
        return None
    gitdir = first.split(":", 1)[1].strip()
    if not os.path.isabs(gitdir):
        gitdir = os.path.normpath(os.path.join(os.path.dirname(dotgit_file), gitdir))
    # gitdir = <primary>/.git/worktrees/<name>; common = <primary>/.git
    common = os.path.dirname(os.path.dirname(gitdir))
    primary = os.path.dirname(common)
    if os.path.isdir(os.path.join(common, "objects")):
        return os.path.realpath(primary)
    return None


def discover_primaries(home: str, max_depth: int) -> tuple[set[str], set[str]]:
    """Walk the scan roots; return (primaries, bare_repos)."""
    primaries: set[str] = set()
    bare: set[str] = set()
    roots = [home] + [os.path.join(home, r) for r in EXTRA_ROOTS]
    for root in roots:
        if not os.path.isdir(root):
            continue
        base_depth = root.rstrip("/").count("/")
        for dirpath, dirnames, filenames in os.walk(root):
            depth = dirpath.rstrip("/").count("/") - base_depth
            if depth > max_depth:
                dirnames[:] = []
                continue
            if dirpath == home:
                dirnames[:] = [d for d in dirnames if d not in DISCOVERY_PRUNE]
            dotgit_dir = os.path.join(dirpath, ".git")
            if os.path.isdir(dotgit_dir):
                primaries.add(os.path.realpath(dirpath))
                dirnames[:] = []  # a repo's innards hold no other primaries
                continue
            if os.path.isfile(dotgit_dir):
                primary = primary_from_gitfile(dotgit_dir)
                if primary:
                    primaries.add(primary)
                dirnames[:] = []
                continue
            # bare repo: HEAD + objects/ + refs/ and no working tree
            if (
                os.path.isfile(os.path.join(dirpath, "HEAD"))
                and os.path.isdir(os.path.join(dirpath, "objects"))
                and os.path.isdir(os.path.join(dirpath, "refs"))
            ):
                bare.add(os.path.realpath(dirpath))
                dirnames[:] = []
    return primaries, bare


def list_worktrees(primary: str) -> list[dict]:
    out = run_git(["-C", primary, "worktree", "list", "--porcelain"])
    if out.returncode != 0:
        return []
    entries: list[dict] = []
    cur: dict = {}
    for line in out.stdout.splitlines():
        if not line.strip():
            if cur:
                entries.append(cur)
                cur = {}
            continue
        key, _, val = line.partition(" ")
        cur[key] = val
    if cur:
        entries.append(cur)
    return entries


def classify(f: WorktreeRow, now: int, min_age: int) -> None:
    """Report-only verdict; mirrors the janitor's gate clause by clause."""
    reasons: list[str] = []
    if f.is_primary:
        f.verdict, f.verdict_reasons = "primary", ["primary checkout"]
        return
    if f.prunable:
        f.verdict, f.verdict_reasons = (
            "prune_registration",
            ["registration path already gone"],
        )
        return
    if f.locked:
        f.verdict, f.verdict_reasons = "keep_locked", ["worktree is locked"]
        return
    if f.live_cwd:
        f.verdict, f.verdict_reasons = "keep_live", ["live process cwd inside worktree"]
        return
    commit_age = now - f.last_commit_epoch
    mtime_age = now - f.newest_mtime_epoch
    if commit_age < min_age or mtime_age < min_age:
        f.verdict = "keep_active"
        f.verdict_reasons = [
            f"younger than 4h (last-commit age {commit_age}s, tree-mtime age {mtime_age}s)"
        ]
        return
    if f.dirty_files > 0:
        f.verdict = "keep_dirty"
        f.verdict_reasons = [f"{f.dirty_files} uncommitted change(s) (porcelain lines)"]
        return
    if not f.head_ancestor_of_origin_main:
        reasons.append("HEAD is not an ancestor of origin/main")
        f.verdict = "keep_unmerged"
        f.verdict_reasons = reasons
        return
    if f.commits_not_on_origin > 0:
        f.verdict = "keep_unpushed"
        f.verdict_reasons = [
            f"{f.commits_not_on_origin} commit(s) absent from every origin ref"
        ]
        return
    f.verdict = "safe_remove"
    f.verdict_reasons = ["clean, merged upstream, idle, aging: full gate passes"]


def gather_worktree(
    primary: str, entry: dict, live: set[str], young_epoch: int
) -> WorktreeRow:
    path = os.path.realpath(entry.get("worktree", ""))
    row = WorktreeRow(path=path, primary=primary)
    row.is_primary = path == os.path.realpath(primary)
    row.locked = "locked" in entry
    row.prunable = "prunable" in entry or not os.path.isdir(path)
    row.head = entry.get("HEAD", "")
    branch_ref = entry.get("branch", "")
    row.branch = branch_ref.removeprefix("refs/heads/") if branch_ref else None
    if row.prunable or row.is_primary:
        return row
    status = run_git(["-C", path, "status", "--porcelain", "--untracked-files=normal"])
    row.dirty_files = len([ln for ln in status.stdout.splitlines() if ln.strip()])
    anc = run_git(["-C", path, "merge-base", "--is-ancestor", "HEAD", "origin/main"])
    row.head_ancestor_of_origin_main = anc.returncode == 0
    cnt = run_git(
        ["-C", path, "rev-list", "--count", "HEAD", "--not", "--remotes=origin"]
    )
    try:
        row.commits_not_on_origin = int(cnt.stdout.strip() or "0")
    except ValueError:
        row.commits_not_on_origin = 1
    log = run_git(["-C", path, "log", "-1", "--format=%ct"])
    try:
        row.last_commit_epoch = int(log.stdout.strip() or "0")
    except ValueError:
        row.last_commit_epoch = int(time.time())
    row.newest_mtime_epoch = newest_mtime(path, young_epoch)
    row.live_cwd = any(c == path or c.startswith(path + "/") for c in live)
    return row


def gather_stores(
    home: str, worktree_paths: set[str], primary_paths: set[str]
) -> list[StoreRow]:
    """Large non-worktree data stores: home top level, plus the named
    sub-stores a top-level number would hide."""
    stores: list[StoreRow] = []
    seen: set[str] = set()

    def add(path: str, cls: str, note: str = "") -> None:
        real = os.path.realpath(path)
        if real in seen or not os.path.isdir(real):
            return
        seen.add(real)
        stores.append(StoreRow(path=real, store_class=cls, note=note))

    try:
        top = sorted(os.listdir(home))
    except OSError:
        top = []
    for name in top:
        p = os.path.join(home, name)
        if not os.path.isdir(p) or os.path.islink(p):
            continue
        if os.path.realpath(p) in primary_paths:
            add(p, "primary-repo")
        elif os.path.realpath(p) in worktree_paths:
            add(p, "worktree")
        elif name == "backups":
            add(p, "backup")
        elif name.startswith("."):
            add(p, "app-data")
        else:
            add(p, "data")
    for sub, cls, note in [
        (".local/share/opencode", "app-data", "opencode session data"),
        (".local/share/opencode/snapshot", "app-data", "opencode snapshots"),
        (".local/share/opencode/storage", "app-data", "opencode storage"),
        (".local/state", "state", "service state (incl. live databases)"),
        (".codex", "app-data", "codex sessions"),
        ("backups", "backup", "local backup legs"),
        ("tmp", "scratch", "stale lane scratch"),
    ]:
        add(os.path.join(home, sub), cls, note)
    # children of ~/backups: each leg is its own disposition item
    bdir = os.path.join(home, "backups")
    if os.path.isdir(bdir):
        try:
            for name in sorted(os.listdir(bdir)):
                add(os.path.join(bdir, name), "backup", "one local backup leg")
        except OSError:
            pass
    add(
        "/var/log/journal",
        "logs",
        "journal incl. foreign machine archives (root-owned)",
    )
    add(
        "/nix/store",
        "nix-store",
        "the Nix store (generation-pinned; janitor scope is the profile, not this tree)",
    )
    return stores


def fill_store_sizes(stores: list[StoreRow], workers: int) -> None:
    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, workers)) as pool:
        sizes = list(pool.map(lambda s: du_bytes(s.path), stores))
    for s, sz in zip(stores, sizes):
        s.size_bytes = sz
    for s in stores:
        if s.store_class not in ("nix-store",):
            s.newest_mtime_epoch = newest_mtime(s.path)


def gib(n: int) -> float:
    return round(n / (1024**3), 2)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--home", default=os.path.expanduser("~"))
    ap.add_argument(
        "--out",
        default=os.path.expanduser("~/.local/state/worktree-janitor/inventory.json"),
        help="JSON index output path",
    )
    ap.add_argument(
        "--report",
        default="",
        help="Markdown report path (default: inventory-report.md beside --out)",
    )
    ap.add_argument(
        "--max-depth", type=int, default=4, help="discovery walk depth from $HOME"
    )
    ap.add_argument("--min-age-hours", type=float, default=MIN_AGE_SECONDS / 3600)
    ap.add_argument(
        "--no-fetch", action="store_true", help="do not fetch primaries first"
    )
    ap.add_argument("--workers", type=int, default=8)
    ap.add_argument(
        "--skip-store-du", action="store_true", help="skip the /nix/store size walk"
    )
    args = ap.parse_args(argv)

    home = os.path.realpath(os.path.expanduser(args.home))
    now = int(time.time())
    min_age = int(args.min_age_hours * 3600)
    young_epoch = now - min_age
    live = live_cwd_paths()

    primaries, bare = discover_primaries(home, args.max_depth)
    fetched: dict[str, bool] = {}
    if not args.no_fetch:

        def fetch_one(p: str) -> tuple[str, bool]:
            try:
                out = run_git(["-C", p, "fetch", "origin", "--quiet"], timeout=60)
                return p, out.returncode == 0
            except Exception:
                return p, False

        with concurrent.futures.ThreadPoolExecutor(
            max_workers=max(1, args.workers)
        ) as pool:
            for p, ok in pool.map(fetch_one, sorted(primaries)):
                fetched[p] = ok

    jobs: list[tuple[str, dict]] = []
    for primary in sorted(primaries):
        for entry in list_worktrees(primary):
            jobs.append((primary, entry))

    def gather(job: tuple[str, dict]):
        primary, entry = job
        try:
            return gather_worktree(primary, entry, live, young_epoch), None
        except Exception as exc:
            return None, f"{entry.get('worktree', '?')}: {exc}"

    rows: list[WorktreeRow] = []
    errors: list[str] = []
    with concurrent.futures.ThreadPoolExecutor(
        max_workers=max(1, args.workers)
    ) as pool:
        for row, err in pool.map(gather, jobs):
            if err:
                errors.append(err)
            elif row:
                rows.append(row)
    # sizes in a second parallel pass (du is the slow part)
    with concurrent.futures.ThreadPoolExecutor(
        max_workers=max(1, args.workers)
    ) as pool:
        sizes = list(
            pool.map(lambda r: du_bytes(r.path) if not r.prunable else 0, rows)
        )
    for r, sz in zip(rows, sizes):
        r.size_bytes = sz
        classify(r, now, min_age)

    worktree_paths = {r.path for r in rows if not r.is_primary}
    primary_paths = {r.path for r in rows if r.is_primary} | primaries
    stores = gather_stores(home, worktree_paths, primary_paths)
    if args.skip_store_du:
        stores = [s for s in stores if s.store_class != "nix-store"]
    fill_store_sizes(stores, args.workers)
    bare_rows = [
        StoreRow(
            path=b,
            size_bytes=du_bytes(b),
            store_class="bare-repo",
            note="bare repository (no working tree)",
        )
        for b in sorted(bare)
    ]
    stores.extend(bare_rows)

    try:
        df_out = run(["df", "-B1", home]).stdout.splitlines()
        df_line = df_out[1] if len(df_out) > 1 else ""
    except Exception:
        df_line = ""

    totals: dict[str, dict] = {}
    for r in rows:
        t = totals.setdefault(r.verdict, {"count": 0, "bytes": 0})
        t["count"] += 1
        t["bytes"] += r.size_bytes

    doc = {
        "generated_at_epoch": now,
        "host_home": home,
        "df": df_line,
        "min_age_seconds": min_age,
        "refs_fetched": fetched,
        "worktrees": [
            {
                "path": r.path,
                "primary": r.primary,
                "branch": r.branch,
                "head": r.head,
                "is_primary": r.is_primary,
                "locked": r.locked,
                "prunable": r.prunable,
                "dirty_files": r.dirty_files,
                "commits_not_on_origin": r.commits_not_on_origin,
                "head_ancestor_of_origin_main": r.head_ancestor_of_origin_main,
                "live_cwd": r.live_cwd,
                "last_commit_epoch": r.last_commit_epoch,
                "newest_mtime_epoch": r.newest_mtime_epoch,
                "size_bytes": r.size_bytes,
                "size_gib": gib(r.size_bytes),
                "verdict": r.verdict,
                "verdict_reasons": r.verdict_reasons,
            }
            for r in sorted(rows, key=lambda r: -r.size_bytes)
        ],
        "stores": [
            {
                "path": s.path,
                "size_bytes": s.size_bytes,
                "size_gib": gib(s.size_bytes),
                "newest_mtime_epoch": s.newest_mtime_epoch,
                "class": s.store_class,
                "note": s.note,
            }
            for s in sorted(stores, key=lambda s: -s.size_bytes)
        ],
        "totals_by_verdict": totals,
        "errors": errors,
    }

    out_path = os.path.expanduser(args.out)
    os.makedirs(os.path.dirname(out_path), exist_ok=True)
    with open(out_path, "w") as fh:
        json.dump(doc, fh, indent=1)
    report_path = args.report or os.path.join(
        os.path.dirname(out_path), "inventory-report.md"
    )
    lines = [
        f"# Worktree + data-store inventory — {time.strftime('%Y-%m-%d %H:%M %Z', time.localtime(now))}",
        "",
        f"df: `{df_line}`",
        "",
        "## Worktree totals by verdict",
        "",
        "| verdict | count | GiB |",
        "|---|---|---|",
    ]
    for verdict in sorted(totals):
        t = totals[verdict]
        lines.append(f"| {verdict} | {t['count']} | {gib(t['bytes'])} |")
    lines += [
        "",
        "## Largest worktrees",
        "",
        "| GiB | verdict | branch | path |",
        "|---|---|---|---|",
    ]
    for r in sorted(rows, key=lambda r: -r.size_bytes)[:60]:
        lines.append(
            f"| {gib(r.size_bytes)} | {r.verdict} | {r.branch or 'detached'} | {r.path} |"
        )
    lines += [
        "",
        "## Largest data stores",
        "",
        "| GiB | class | path | note |",
        "|---|---|---|---|",
    ]
    for s in sorted(stores, key=lambda s: -s.size_bytes)[:40]:
        lines.append(f"| {gib(s.size_bytes)} | {s.store_class} | {s.path} | {s.note} |")
    if errors:
        lines += ["", "## Errors (facts unreadable; treated as keep)", ""] + [
            f"- {e}" for e in errors
        ]
    with open(report_path, "w") as fh:
        fh.write("\n".join(lines) + "\n")

    print(f"inventory: {len(rows)} worktrees, {len(stores)} stores, index {out_path}")
    for verdict in sorted(totals):
        t = totals[verdict]
        print(f"  {verdict:20s} {t['count']:5d}  {gib(t['bytes']):10.2f} GiB")
    return 0


if __name__ == "__main__":
    sys.exit(main())
