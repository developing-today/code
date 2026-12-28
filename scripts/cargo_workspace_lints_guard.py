#!/usr/bin/env python3
"""Cargo workspace lints validator (#25344).

RFC 3389 ``[workspace.lints]`` only helps when every member
opts in with ``lints.workspace = true`` and lint priorities
do not invert: a lint group (e.g. ``clippy::all``) carries a
lower priority than individual lints so specific settings
win.  A group at equal-or-higher priority silently overrides
the individual entries, and a member that never opts in (or
redefines a workspace lint locally without a recorded
reason) drifts from the workspace policy.  Pure decision
core; live manifest scanning stays with the umbrella.
"""

from __future__ import annotations

from dataclasses import dataclass, field

LEVELS = ("allow", "warn", "deny", "forbid")


@dataclass(frozen=True)
class WorkspaceLint:
    name: str
    level: str = "warn"
    priority: int = 0
    is_group: bool = False


@dataclass(frozen=True)
class Member:
    name: str
    inherits_workspace_lints: bool = True
    # (lint name, level, reason) local overrides
    local_overrides: tuple = field(default_factory=tuple)


def validate(workspace_lints, members) -> list:
    findings = []
    by_name = {}
    for lint in workspace_lints:
        if lint.level not in LEVELS:
            findings.append(
                f"workspace lint {lint.name}: level "
                f"{lint.level!r} is not one of {LEVELS}"
            )
        prior = by_name.setdefault(lint.name, lint)
        if prior is not lint and (
            prior.level != lint.level or prior.priority != lint.priority
        ):
            findings.append(
                f"workspace lint {lint.name}: duplicate entries "
                f"disagree on level/priority"
            )
    groups = [l for l in workspace_lints if l.is_group]
    singles = [l for l in workspace_lints if not l.is_group]
    for group in groups:
        for single in singles:
            if group.priority >= single.priority:
                findings.append(
                    f"priority inversion: group {group.name} "
                    f"(priority {group.priority}) must sit below "
                    f"individual lint {single.name} (priority "
                    f"{single.priority}) or it silently wins"
                )
    for member in members:
        if not member.inherits_workspace_lints:
            findings.append(
                f"member {member.name}: missing "
                f"lints.workspace = true opt-in (RFC 3389); "
                f"workspace lint policy does not apply"
            )
        for name, level, reason in member.local_overrides:
            if level not in LEVELS:
                findings.append(
                    f"member {member.name}: override {name} has unknown level {level!r}"
                )
            if name in by_name and not reason:
                findings.append(
                    f"member {member.name}: local override of "
                    f"workspace lint {name} needs a recorded "
                    f"reason, not silent drift"
                )
    return findings


def _self_check() -> None:
    lints = [
        WorkspaceLint("clippy::all", "warn", -1, True),
        WorkspaceLint("clippy::pedantic", "allow", 0),
    ]
    assert validate(lints, [Member("a"), Member("b")]) == []
    assert validate(lints, [Member("c", False)])
    assert validate(
        [WorkspaceLint("g", "warn", 5, True), WorkspaceLint("s", "deny", 0)],
        [Member("a")],
    )
    print("cargo_workspace_lints_guard self-check ok")


if __name__ == "__main__":
    _self_check()
