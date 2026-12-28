#!/usr/bin/env python3
"""Sync worktree cleanup guard (code#27582).

A script that mktemp-creates a worktree must install a cleanup trap
before creation, remove it on every exit path, and never leak
multi-GB trees. Pure policy core over script facts.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class Script:
    creates_mktemp_worktree: bool
    trap_before_create: bool
    trap_covers_exit_int_term: bool
    removes_worktree_and_dir: bool
    prune_after_remove: bool
    leaked_bytes: int


def evaluate(s: Script) -> list[str]:
    f = []
    if not s.creates_mktemp_worktree:
        return f
    if not s.trap_before_create:
        f.append("no-cleanup-trap-before-mktemp")
    if not s.trap_covers_exit_int_term:
        f.append("trap-misses-signal-paths")
    if not s.removes_worktree_and_dir:
        f.append("cleanup-leaves-worktree-registered")
    if not s.prune_after_remove:
        f.append("no-worktree-prune-after-remove")
    if s.leaked_bytes > 0:
        f.append("leaked-worktree-bytes-present")
    return f


def _self_check() -> None:
    assert evaluate(Script(True, True, True, True, True, 0)) == []
    assert evaluate(Script(True, False, False, False, False, 4 * 1024**3))
    print("sync_worktree_cleanup_guard self-check ok")


if __name__ == "__main__":
    _self_check()
