#!/usr/bin/env python3
"""Bedside enforcement-surface guard (#11756, BA-W01 L7).

History, media fetch, exports, summaries/reports and background jobs
all route through the evaluator with the initiating principal. The
denial shape is identical for absent and forbidden objects so the
surface never leaks existence.
"""

from __future__ import annotations

from dataclasses import dataclass

SURFACES = {"history", "media", "export", "summary", "job"}
DENIAL = {"allowed": False, "error": "not_found_or_forbidden"}


@dataclass(frozen=True)
class Request:
    surface: str
    principal: str | None
    object_exists: bool
    principal_may_access: bool
    purpose: str | None = None
    evaluated_at: str = "request"  # "request" | "link_mint"
    job_principal: str | None = None


def evaluate(request: Request) -> dict:
    if request.surface not in SURFACES:
        return dict(DENIAL)
    if not request.principal:
        return dict(DENIAL)
    if request.surface == "export" and not request.purpose:
        return dict(DENIAL)
    if request.surface == "media" and request.evaluated_at != "request":
        # A minted link is not authorization; re-evaluate at fetch time.
        return dict(DENIAL)
    if request.surface == "job" and request.job_principal != request.principal:
        # Jobs run as the initiating principal, never a service identity.
        return dict(DENIAL)
    if not request.object_exists or not request.principal_may_access:
        return dict(DENIAL)
    return {"allowed": True, "error": None}


_CLASS_RANK = {"public": 0, "household": 1, "private": 2, "sensitive": 3}


def summary_classification(source_classes: list[str]) -> str:
    """A summary inherits the highest classification of its sources."""
    if not source_classes:
        return "sensitive"  # unknown provenance fails closed
    return max(source_classes, key=lambda c: _CLASS_RANK.get(c, 3))


def self_check() -> None:
    ok = Request("history", "drew", True, True)
    assert evaluate(ok)["allowed"]
    absent = evaluate(Request("history", "drew", False, True))
    forbidden = evaluate(Request("history", "drew", True, False))
    assert absent == forbidden == DENIAL
    assert summary_classification(["public", "private"]) == "private"


if __name__ == "__main__":
    self_check()
    print("bedside_enforcement_guard self-check ok")
