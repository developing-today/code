#!/usr/bin/env python3
"""Three-machine demonstration guard (#15112, slice 4 of #14862).

Demo record rules: an Actions runner serves, two further
machines join as players, the game artifact is compiled
exactly once and downloaded (not rebuilt) on joining
machines and re-runs, a real game completes, and the record
(run ids, artifact id, game record) lands on the parent.
The metered-runner leg is named with its reason, never a
default.  Pure decision core; the live demo stays with the
umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class Demo:
    demo_id: str
    server_machine: str = "actions"
    player_machines: tuple = ("runner-a", "laptop")
    compile_count: int = 1
    artifact_id: str = "artifact-1"
    joiners_downloaded_artifact: bool = True
    joiners_rebuilt: bool = False
    game_completed: bool = True
    record_on_parent: bool = True
    metered_leg_reason_named: bool = True


def validate(demos) -> list:
    findings = []
    for d in demos:
        machines = (d.server_machine,) + tuple(d.player_machines)
        if len(set(machines)) != 3:
            findings.append(
                f"{d.demo_id}: three distinct machines (server + two players), got {machines}"
            )
        if d.compile_count != 1:
            findings.append(f"{d.demo_id}: compile exactly once, got {d.compile_count}")
        if not d.artifact_id:
            findings.append(f"{d.demo_id}: artifact id recorded")
        if not d.joiners_downloaded_artifact:
            findings.append(
                f"{d.demo_id}: joining machines download the existing artifact"
            )
        if d.joiners_rebuilt:
            findings.append(f"{d.demo_id}: joining machines never rebuild the artifact")
        if not d.game_completed:
            findings.append(
                f"{d.demo_id}: a short real game completes across the three machines"
            )
        if not d.record_on_parent:
            findings.append(
                f"{d.demo_id}: run ids, artifact id and game record land on the parent issue"
            )
        if not d.metered_leg_reason_named:
            findings.append(
                f"{d.demo_id}: metered-runner leg names its reason, never a default"
            )
    return findings


def _self_check() -> None:
    assert validate([Demo("d1")]) == []
    assert validate([Demo("d2", compile_count=2)])
    print("three_machine_demo_guard self-check ok")


if __name__ == "__main__":
    _self_check()
