#!/usr/bin/env python3
"""Guard for the hosted-worlds v4 public-server outline (code#6286).

Entry needs the v3 design written with questions answered or
explicitly deferred. The outline must cover sharding, private
tunnels, abuse controls, cost and operator tooling, and be checked
against the Phase 14 principles; hosted is a backstop, never a
requirement.
"""

from __future__ import annotations

PRINCIPLES = (
    "local_first",
    "hostable_any_scale",
    "p2p_equals_hosted",
    "hosted_backstop_not_requirement",
)
TOPICS = (
    "sharding",
    "private_tunnels",
    "abuse_controls",
    "cost_model",
    "operator_tooling",
)


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    if record.get("dissolved_into_previous"):
        if not record.get("drop_note_recorded"):
            findings.append("dissolved step closed without drop-rule note")
        return findings
    if not record.get("previous_design_written"):
        findings.append("entry condition: previous step design not written")
    if not record.get("previous_questions_dispositioned"):
        findings.append("previous open questions not answered or explicitly deferred")
    outline = record.get("outline") or {}
    for topic in TOPICS:
        if not outline.get(topic):
            findings.append(f"outline missing {topic}")
    if not outline.get("open_questions"):
        findings.append("open questions not enumerated")
    if not outline.get("dependencies_named"):
        findings.append("dependencies not named")
    principles = record.get("principles_checked") or {}
    for principle in PRINCIPLES:
        if principle not in principles:
            findings.append(f"Phase 14 principle {principle} not checked")
        elif principles[principle] == "tension" and not record.get("tensions_named"):
            findings.append(f"tension with {principle} not named in outline")
    if record.get("hosted_required_for_p2p"):
        findings.append("hosted instance required for p2p behavior")
    if not record.get("next_step_breakdown"):
        findings.append("next-step issue breakdown missing")
    return findings


def _self_check() -> None:
    good = {
        "previous_design_written": True,
        "previous_questions_dispositioned": True,
        "outline": {t: True for t in TOPICS}
        | {"open_questions": ["q"], "dependencies_named": True},
        "principles_checked": {p: "ok" for p in PRINCIPLES},
        "next_step_breakdown": ["#1"],
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("hosted_world_public_server_guard self-check OK")


if __name__ == "__main__":
    _self_check()
