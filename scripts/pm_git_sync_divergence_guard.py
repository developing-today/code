#!/usr/bin/env python3
"""pm-git-sync divergence guard (#12520).

Classify a clone against its upstream before any sync action. Behind-only
and clean may fast-forward; ahead-only must alert (local commits would be
stranded by a reset); ahead+behind is diverged and must never auto-merge
or reset; a dirty tree blocks fast-forward; another worktree holding the
branch blocks checkout. Unknown counts fail closed.
"""


def decide(ahead, behind, dirty=False, branch_held_elsewhere=False):
    """Return (action, findings)."""
    if (
        not isinstance(ahead, int)
        or not isinstance(behind, int)
        or ahead < 0
        or behind < 0
    ):
        return "refuse", ["unknown-divergence-counts"]
    findings = []
    if ahead and behind:
        findings.append(f"diverged:ahead={ahead},behind={behind}")
        if dirty:
            findings.append("dirty-tree")
        return "alert-diverged", findings
    if ahead:
        return "alert-ahead-only", [f"ahead-only:{ahead}"]
    if behind:
        if dirty:
            return "refuse", ["dirty-tree-blocks-fast-forward"]
        if branch_held_elsewhere:
            return "refuse", ["branch-held-by-other-worktree"]
        return "fast-forward", []
    if dirty:
        return "noop", ["dirty-tree"]
    return "noop", []


def _self_check():
    assert decide(0, 3) == ("fast-forward", [])
    assert decide(2, 2)[0] == "alert-diverged"
    print("pm_git_sync_divergence_guard self-check ok")


if __name__ == "__main__":
    _self_check()
