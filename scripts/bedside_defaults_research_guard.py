#!/usr/bin/env python3
"""Bedside defaults/research guard (#9368, BA-W04).

Policy contracts are portable and versioned; every setting is
explicitly override, inherited, default, or recommendation —
never an unlabelled value.  Generated refresh is opt-in and
off by default; cancelled or disabled proposals cannot be
bulk-accepted; custom/disabled/cancelled choices survive
canonical updates and migrations.  Research jobs carry only
permitted history/comment context, and evidence intake keeps
attachment provenance.  Pure decision core; live wiring stays
with the umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass

STATES = ("override", "inherited", "default", "recommendation")
SCOPES = ("entity", "selection", "subtree", "category",
          "report-section")
PROPOSAL_STATES = ("pending", "accepted", "cancelled", "disabled")


@dataclass(frozen=True)
class Setting:
    key: str
    state: str                  # one of STATES
    scope: str = "entity"
    contract_version: int = 1


@dataclass(frozen=True)
class Proposal:
    proposal_id: str
    state: str                  # one of PROPOSAL_STATES
    bulk_accepted: bool = False


@dataclass(frozen=True)
class RefreshPlan:
    auto_refresh_opt_in: bool = False
    include: tuple = ()
    exclude: tuple = ()
    summary: str = "per-item"   # per-item | aggregate


@dataclass(frozen=True)
class ResearchJob:
    job_id: str
    context_permitted: bool = True
    evidence_provenance: str = ""


def validate(settings, proposals, plan, jobs,
             preserved_choices=()) -> list:
    findings = []
    for s in settings:
        if s.state not in STATES:
            findings.append(
                f"{s.key}: unlabelled state {s.state!r}; must be "
                f"override/inherited/default/recommendation")
        if s.scope not in SCOPES:
            findings.append(f"{s.key}: unknown scope {s.scope!r}")
        if s.contract_version < 1:
            findings.append(
                f"{s.key}: policy contract must be versioned")
    for p in proposals:
        if p.state not in PROPOSAL_STATES:
            findings.append(
                f"{p.proposal_id}: unknown proposal state "
                f"{p.state!r}")
        elif p.state in ("cancelled", "disabled") \
                and p.bulk_accepted:
            findings.append(
                f"{p.proposal_id}: {p.state} proposal cannot "
                f"be bulk-accepted")
    overlap = set(plan.include) & set(plan.exclude)
    if overlap:
        findings.append(
            f"refresh include/exclude overlap: {sorted(overlap)}")
    if plan.summary not in ("per-item", "aggregate"):
        findings.append(
            f"refresh summary {plan.summary!r} must be "
            f"per-item or aggregate")
    for job in jobs:
        if not job.context_permitted:
            findings.append(
                f"{job.job_id}: research context must come "
                f"only from permitted history/comments")
        if not job.evidence_provenance.strip():
            findings.append(
                f"{job.job_id}: evidence intake needs "
                f"attachment provenance")
    for choice in preserved_choices:
        if choice not in ("custom", "disabled", "cancelled"):
            findings.append(
                f"preserved choice {choice!r} is not a "
                f"custom/disabled/cancelled choice")
    return findings


def refresh_enabled(plan: RefreshPlan) -> bool:
    """Generated refresh runs only on explicit opt-in."""
    return bool(plan.auto_refresh_opt_in)


def _self_check() -> None:
    sound = validate(
        [Setting("theme", "override")],
        [Proposal("p1", "pending")],
        RefreshPlan(include=("a",)),
        [ResearchJob("j1", evidence_provenance="upload:u1")],
        preserved_choices=("custom",))
    assert sound == [], sound
    assert refresh_enabled(RefreshPlan()) is False
    bad = validate([], [Proposal("p2", "cancelled", True)],
                   RefreshPlan(), [])
    assert bad
    print("bedside_defaults_research_guard self-check OK")


if __name__ == "__main__":
    _self_check()
