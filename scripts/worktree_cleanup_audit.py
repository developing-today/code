#!/usr/bin/env python3
"""Temp-worktree cleanup-trap audit (code#27582).

A script that creates a mktemp worktree without an EXIT trap leaks the
whole checkout (~4GB) on any failure path. Audit shell source for
temp-dir/worktree creation not covered by a cleanup trap.
"""

from __future__ import annotations

import re

ASSIGN_RE = re.compile(
    r"^\s*(?:local\s+|export\s+)?([A-Za-z_][A-Za-z0-9_]*)=.*mktemp\b"
)
WORKTREE_RE = re.compile(
    r'git\s+(?:-C\s+\S+\s+)?worktree\s+add\s+.*"?\$\{?([A-Za-z_][A-Za-z0-9_]*)\}?"?'
)
TRAP_RE = re.compile(r"^\s*trap\s+(.+?)\s+([A-Z]+(?:\s+[A-Z]+)*)\s*$")


def _trap_covers(lines: list[str], var: str) -> tuple[bool, list[str]]:
    problems = []
    saw_trap = False
    for line in lines:
        m = TRAP_RE.match(line)
        if not m:
            continue
        saw_trap = True
        body, signals = m.group(1), m.group(2).split()
        if "EXIT" not in signals and "0" not in signals:
            problems.append(f"trap for ${var} lacks EXIT: {line.strip()}")
            continue
        if f"${var}" in body or f"${{{var}}}" in body:
            if "rm -rf" in body or "worktree remove" in body:
                return True, []
            problems.append(f"trap references ${var} but never removes it")
    if not saw_trap:
        problems.append(f"no cleanup trap for temp worktree ${var} (leaks on failure)")
    return False, problems


def audit(text: str) -> list[str]:
    lines = text.splitlines()
    temp_vars: list[str] = []
    for line in lines:
        m = ASSIGN_RE.match(line)
        if m and m.group(1) not in temp_vars:
            temp_vars.append(m.group(1))
    worktree_vars = []
    for line in lines:
        m = WORKTREE_RE.search(line)
        if m and m.group(1) not in worktree_vars:
            worktree_vars.append(m.group(1))
    findings: list[str] = []
    for var in worktree_vars or temp_vars:
        covered, problems = _trap_covers(lines, var)
        if not covered:
            findings.extend(problems or [f"temp worktree ${var} not trap-cleaned"])
    return findings


def plan_cleanup(var: str, *, keep_on_failure: bool = False) -> str:
    """Canonical trap line a script should carry right after mktemp."""
    if keep_on_failure:
        return f'trap \'[ "$?" -eq 0 ] && rm -rf "${var}"\' EXIT'
    return f"trap 'rm -rf \"${var}\"' EXIT"


def _self_check() -> None:
    leaky = 'wt=$(mktemp -d)\ngit worktree add "$wt" HEAD\nmake -C "$wt"\n'
    assert audit(leaky)
    fixed = 'wt=$(mktemp -d)\ntrap \'rm -rf "$wt"\' EXIT\ngit worktree add "$wt" HEAD\n'
    assert audit(fixed) == []
    print("worktree_cleanup_audit self-check ok")


if __name__ == "__main__":
    _self_check()
