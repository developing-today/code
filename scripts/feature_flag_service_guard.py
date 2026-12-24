#!/usr/bin/env python3
"""Feature-flag service guard (#25909).

OpenFeature API over a Workers-runnable evaluation backend, flag
definitions in Git, an OFREP endpoint, OTel evaluation
conventions, audit of every flag change, and canary / alpha /
beta / percentage rollouts inspectable from both PM and ID.
Percentage bucketing is deterministic per subject so raising a
rollout never un-enables an already-enabled subject. Pure core;
the live service stays with the umbrella.
"""
from __future__ import annotations

import hashlib
from dataclasses import dataclass

REQUIRED_AUDIT_FIELDS = ("actor", "before", "after", "reason")
ROLLOUT_STAGES = ("canary", "alpha", "beta", "percentage")


@dataclass(frozen=True)
class FlagService:
    name: str
    api: str = "openfeature"
    backend: str = "workers"
    definitions_source: str = "git"
    definitions_versioned: bool = True
    ofrep_endpoint: bool = True
    otel_evaluation: bool = True
    audit_every_change: bool = True
    audit_fields: tuple = REQUIRED_AUDIT_FIELDS
    rollout_stages: tuple = (("canary", 1), ("alpha", 5),
                             ("beta", 25), ("percentage", 50))
    deterministic_hashing: bool = True
    kill_switch: bool = True
    default_value_safe: bool = True
    inspectable_pm: bool = True
    inspectable_id: bool = True


def bucket(flag_key: str, subject: str) -> int:
    """Deterministic 0..99 bucket for (flag, subject)."""
    digest = hashlib.sha256(f"{flag_key}:{subject}".encode()).digest()
    return int.from_bytes(digest[:4], "big") % 100


def enabled_for(flag_key: str, subject: str, percentage: float) -> bool:
    return bucket(flag_key, subject) < percentage


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        if it.api != "openfeature":
            f.append(f"{p} evaluation API is {it.api!r}, not OpenFeature")
        if it.backend != "workers":
            f.append(f"{p} backend {it.backend!r} is not "
                     f"Workers-runnable")
        if it.definitions_source != "git":
            f.append(f"{p} flag definitions live in "
                     f"{it.definitions_source!r}, not Git")
        if not it.definitions_versioned:
            f.append(f"{p} flag definitions are not versioned")
        if not it.ofrep_endpoint:
            f.append(f"{p} no OFREP endpoint")
        if not it.otel_evaluation:
            f.append(f"{p} evaluations do not follow OTel conventions")
        if not it.audit_every_change:
            f.append(f"{p} flag changes are not all audited")
        missing = [x for x in REQUIRED_AUDIT_FIELDS
                   if x not in it.audit_fields]
        if missing:
            f.append(f"{p} audit record missing fields {missing}")
        names = [stage for stage, _ in it.rollout_stages]
        if names != list(ROLLOUT_STAGES):
            f.append(f"{p} rollout stages {names} != "
                     f"{list(ROLLOUT_STAGES)}")
        pcts = [pct for _, pct in it.rollout_stages]
        if any(not 0 <= pct <= 100 for pct in pcts):
            f.append(f"{p} rollout percentage outside 0..100")
        if pcts != sorted(pcts):
            f.append(f"{p} rollout percentages not monotonic: {pcts}")
        if not it.deterministic_hashing:
            f.append(f"{p} percentage bucketing is not deterministic")
        if not it.kill_switch:
            f.append(f"{p} no kill switch")
        if not it.default_value_safe:
            f.append(f"{p} default value is not the safe value")
        if not (it.inspectable_pm and it.inspectable_id):
            f.append(f"{p} rollouts must be inspectable from both "
                     f"PM and ID")
    return f


def self_check() -> None:
    good = FlagService("flags")
    assert validate([good]) == [], validate([good])
    assert bucket("f", "subject-1") == bucket("f", "subject-1")
    for i in range(50):
        subject = f"subject-{i}"
        if enabled_for("f", subject, 10):
            assert enabled_for("f", subject, 50), \
                "raising rollout must not un-enable a subject"
    bad = FlagService("flags", audit_every_change=False)
    assert validate([bad]), "unaudited changes must be flagged"


if __name__ == "__main__":
    self_check()
    print("feature_flag_service_guard: ok")
