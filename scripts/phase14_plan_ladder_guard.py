#!/usr/bin/env python3
"""Phase 14 plan-of-record ladder guard (#6312).

All seven themes are planned with a v1-v4 ladder each; hosted
worlds + discovery first, agents-in-worlds the differentiating
spike. Local-first always, hosted version intended, self-hosting
fully usable, direct peer transfer wherever possible, hosted
resources an offloadable backstop never a requirement.
Pure decision core; the epic stays open.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class Theme:
    theme_id: str
    ladder_v1_to_v4_filed: bool = True
    local_first_preserved: bool = True
    self_host_fully_usable: bool = True
    direct_peer_transfer_where_possible: bool = True
    hosted_is_backstop_not_requirement: bool = True
    operator_openness_choice_respected: bool = True
    first_class_clients: bool = True
    sequence_respects_hosted_discovery_first: bool = True


def validate(items) -> list:
    findings = []
    for it in items:
        if it.ladder_v1_to_v4_filed is not True:
            findings.append(f"{it.theme_id}: theme carries a filed v1-v4 ladder")
        if it.local_first_preserved is not True:
            findings.append(
                f"{it.theme_id}: local-first remains the goal for this theme"
            )
        if it.self_host_fully_usable is not True:
            findings.append(
                f"{it.theme_id}: others hosting a small or large server get complete usability"
            )
        if it.direct_peer_transfer_where_possible is not True:
            findings.append(
                f"{it.theme_id}: users transfer/interact directly wherever possible"
            )
        if it.hosted_is_backstop_not_requirement is not True:
            findings.append(
                f"{it.theme_id}: hosted resources are an offloadable backstop, not a requirement"
            )
        if it.operator_openness_choice_respected is not True:
            findings.append(
                f"{it.theme_id}: operators open their instance only as much as they choose"
            )
        if it.first_class_clients is not True:
            findings.append(
                f"{it.theme_id}: clients are first-class, not an afterthought surface"
            )
        if it.sequence_respects_hosted_discovery_first is not True:
            findings.append(
                f"{it.theme_id}: sequencing keeps hosted worlds + discovery first, agents-in-worlds as spike"
            )
    return findings


def _self_check() -> None:
    assert validate([Theme("x1")]) == []
    assert validate([Theme("x2", ladder_v1_to_v4_filed=False)])
    print("phase14_plan_ladder_guard self-check ok")


if __name__ == "__main__":
    _self_check()
