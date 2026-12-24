#!/usr/bin/env python3
"""Guard durable OpenCode work against $TMPDIR placement (#1862).

Clones under a temp root lost HEAD/config/loose refs, consistent with
an OS temp cleaner reaping files by access age. Durable clones and
worktrees belong under ~/.local/share/opencode, not $TMPDIR; moving
them requires a complete inventory, and the deletion cause needs
dirhelper/fs_usage evidence rather than a plausible story.
"""

import math
import posixpath


def _canonical(path):
    if not isinstance(path, str) or not path.startswith("/"):
        return None
    return posixpath.normpath(path)


def _under(path, root):
    return path == root or path.startswith(root + "/")


def evaluate(state):
    """Keys: scratch_root, tmp_root, home_root, root_is_symlink,
    durable_work_present, inventory_complete, needed_items_moved,
    cause_evidence, idle_days, os_temp_cleaner_days."""
    root = _canonical(state.get("scratch_root"))
    tmp_root = _canonical(state.get("tmp_root"))
    home_root = _canonical(state.get("home_root"))
    if root is None or tmp_root is None or home_root is None:
        return ["malformed-scratch-root"]

    findings = []
    durable = bool(state.get("durable_work_present"))
    under_tmp = _under(root, tmp_root)
    durable_home = home_root + "/.local/share/opencode"
    if state.get("root_is_symlink"):
        findings.append("scratch-root-symlink-unresolved")
    if durable and under_tmp:
        findings.append("durable-work-under-tmp")
        if not state.get("inventory_complete"):
            findings.append("migration-inventory-incomplete")
        if not state.get("needed_items_moved"):
            findings.append("needed-items-not-moved")
    if durable and not _under(root, durable_home):
        findings.append("scratch-root-not-durable-home")
    if state.get("cause_evidence") not in ("dirhelper", "fs_usage"):
        findings.append("deletion-cause-unproven")

    idle = state.get("idle_days")
    cleaner = state.get("os_temp_cleaner_days")
    if (
        isinstance(idle, bool)
        or isinstance(cleaner, bool)
        or not isinstance(idle, (int, float))
        or not isinstance(cleaner, (int, float))
        or not math.isfinite(idle)
        or not math.isfinite(cleaner)
        or idle < 0
        or cleaner <= 0
    ):
        findings.append("malformed-age-evidence")
    elif durable and under_tmp and idle >= cleaner:
        findings.append("idle-durable-work-at-cleaner-risk")
    return findings


def _self_check():
    base = {
        "scratch_root": "/home/user/.local/share/opencode/worktrees",
        "tmp_root": "/tmp",
        "home_root": "/home/user",
        "root_is_symlink": False,
        "durable_work_present": True,
        "inventory_complete": True,
        "needed_items_moved": True,
        "cause_evidence": "fs_usage",
        "idle_days": 10,
        "os_temp_cleaner_days": 3,
    }
    assert evaluate(base) == []
    assert "durable-work-under-tmp" in evaluate(
        {**base, "scratch_root": "/tmp/opencode/worktrees"}
    )
    print("tmp_durable_root_guard self-check ok")


if __name__ == "__main__":
    _self_check()
