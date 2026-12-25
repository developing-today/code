#!/usr/bin/env python3
"""PM git-sync rebuild receipt guard (#12520).

Rebuild commits that change files left the laptop's main ahead and
behind at once, while sync reported success. This pure core names
the receipt contract: a successful sync receipt shows ahead=0 and
behind=0 against origin, a diverged main is never reported as a
successful update, local file-changing commits are preserved and
named (never silently dropped or rewritten), a dirty tree blocks
the fast-forward with a named reason, and the receipt binds the
before/after SHAs it claims.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class Receipt:
    checkout: str
    ahead: int = 0
    behind: int = 0
    reported_success: bool = True
    local_commits_preserved: bool = True
    local_commits_named: bool = True
    dirty_tree_blocks_ff: bool = True
    binds_before_after_sha: bool = True


def validate(items) -> list:
    f = []
    for r in items:
        p = f"{r.checkout}:"
        if r.ahead < 0 or r.behind < 0:
            f.append(f"{p} ahead/behind counts cannot be negative")
        if r.reported_success and (r.ahead > 0 or r.behind > 0):
            f.append(
                f"{p} sync reported success while main is ahead {r.ahead} / behind {r.behind}; diverged is not updated"
            )
        if r.ahead > 0 and not r.local_commits_preserved:
            f.append(f"{p} local file-changing commits not preserved across sync")
        if r.ahead > 0 and not r.local_commits_named:
            f.append(f"{p} local commits ahead of origin must be named in the receipt")
        if not r.dirty_tree_blocks_ff:
            f.append(f"{p} dirty tree must block the fast-forward with a named reason")
        if not r.binds_before_after_sha:
            f.append(f"{p} receipt must bind the before/after SHAs it claims")
    return f


def _sound():
    return Receipt("laptop-main")


def _self_check():
    assert validate([_sound()]) == []
    assert validate(
        [Receipt("laptop-main", ahead=2, behind=3, local_commits_preserved=False)]
    )
    print("pm_git_sync_rebuild_receipt_guard self-check OK")


if __name__ == "__main__":
    _self_check()
