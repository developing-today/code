#!/usr/bin/env python3
"""Gate-classification tests for worktree_inventory.py.

Oracle: Drew's worktree policy on code issue #6884 (age gate 4h; the
2026-11-10/11 provably-safe gate) plus the 2026-12-24 cleanup brief's
safety order (dirty or unlanded work is reported, never removed).
The inventory is report-only, so the tests pin the verdict each fact
set must produce — a wrong verdict here is what would mislead a
removal pass, which is the failure these tests exist to catch.
"""

import importlib.util
import os
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
SPEC = importlib.util.spec_from_file_location(
    "worktree_inventory", os.path.join(HERE, "..", "bin", "worktree_inventory.py")
)
inv = importlib.util.module_from_spec(SPEC)
sys.modules["worktree_inventory"] = inv
SPEC.loader.exec_module(inv)

NOW = int(time.time())
MIN_AGE = inv.MIN_AGE_SECONDS


def row(**kw):
    base = dict(
        path="/x/wt",
        primary="/x/code",
        branch="lane/x",
        head="abc",
        is_primary=False,
        locked=False,
        prunable=False,
        dirty_files=0,
        commits_not_on_origin=0,
        head_ancestor_of_origin_main=True,
        live_cwd=False,
        last_commit_epoch=NOW - 90000,
        newest_mtime_epoch=NOW - 90000,
        size_bytes=1000,
    )
    base.update(kw)
    return inv.WorktreeRow(**base)


def verdict(**kw):
    r = row(**kw)
    inv.classify(r, NOW, MIN_AGE)
    return r.verdict


def test_full_gate_passes():
    assert verdict() == "safe_remove"


def test_primary_never_removed():
    assert verdict(is_primary=True) == "primary"


def test_prunable_registration():
    assert verdict(prunable=True) == "prune_registration"


def test_locked_kept():
    assert verdict(locked=True) == "keep_locked"


def test_live_cwd_kept():
    assert verdict(live_cwd=True) == "keep_live"


def test_young_commit_kept():
    assert verdict(last_commit_epoch=NOW - 60) == "keep_active"


def test_young_mtime_kept():
    assert verdict(newest_mtime_epoch=NOW - 60) == "keep_active"


def test_dirty_reported_never_removed():
    v = verdict(dirty_files=3)
    assert v == "keep_dirty", v


def test_unpushed_kept():
    assert verdict(commits_not_on_origin=2) == "keep_unpushed"


def test_unmerged_kept():
    assert verdict(head_ancestor_of_origin_main=False) == "keep_unmerged"


def test_dirty_beats_unpushed():
    # A dirty worktree is reported as dirty first: dirt is the fact a
    # human must resolve before push state even matters.
    assert verdict(dirty_files=1, commits_not_on_origin=5) == "keep_dirty"


def main():
    tests = [v for k, v in sorted(globals().items()) if k.startswith("test_")]
    for t in tests:
        t()
        print(f"ok {t.__name__}")
    print(f"{len(tests)} tests passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
