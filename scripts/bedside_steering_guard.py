#!/usr/bin/env python3
"""Bedside steering guard (#9370, BA-W06).

General and contextual steering requests persist versioned
target ids/revisions, rationale, and only allowed context.
Delivery is server-enforced, idempotent, and signed-scoped;
retry/cancel/deadline receipts exist; manual/export mode is
labeled honestly, never dressed as queued orchestration.
The existing fleet orchestration is used, not a shadow
queue.  Pure decision core; live wiring stays with the
umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass

TARGET_KINDS = ("general", "item", "variant", "group",
                "category", "store", "report-section",
                "selection")
MODES = ("orchestrated", "manual-export")


@dataclass(frozen=True)
class SteeringRequest:
    request_id: str
    target_kind: str
    target_id: str = ""
    target_revision: int = 0
    rationale: str = ""
    context_allowed: bool = True
    mode: str = "orchestrated"
    idempotency_key: str = ""
    callback_signed_scoped: bool = False
    deadline_set: bool = False
    shadow_queue: bool = False


def validate(requests) -> list:
    findings = []
    seen_keys = set()
    for r in requests:
        if r.target_kind not in TARGET_KINDS:
            findings.append(
                f"{r.request_id}: unknown target kind "
                f"{r.target_kind!r}")
        if r.target_kind != "general":
            if not r.target_id.strip():
                findings.append(
                    f"{r.request_id}: contextual request "
                    f"needs a target id")
            if r.target_revision < 1:
                findings.append(
                    f"{r.request_id}: target revision must "
                    f"be persisted (versioned)")
        if not r.rationale.strip():
            findings.append(
                f"{r.request_id}: rationale must be persisted")
        if not r.context_allowed:
            findings.append(
                f"{r.request_id}: only allowed context may "
                f"be attached")
        if r.mode not in MODES:
            findings.append(
                f"{r.request_id}: mode {r.mode!r} must be "
                f"orchestrated or honestly labeled "
                f"manual-export")
        if r.shadow_queue:
            findings.append(
                f"{r.request_id}: use existing fleet "
                f"orchestration, not a shadow queue")
        if r.mode == "orchestrated":
            if not r.idempotency_key.strip():
                findings.append(
                    f"{r.request_id}: delivery must be "
                    f"idempotent (key required)")
            elif r.idempotency_key in seen_keys:
                findings.append(
                    f"{r.request_id}: duplicate idempotency "
                    f"key {r.idempotency_key!r}")
            seen_keys.add(r.idempotency_key)
            if not r.callback_signed_scoped:
                findings.append(
                    f"{r.request_id}: callbacks must be "
                    f"signed and scoped")
            if not r.deadline_set:
                findings.append(
                    f"{r.request_id}: retry/cancel needs a "
                    f"deadline receipt")
    return findings


def _sound() -> SteeringRequest:
    return SteeringRequest(
        "r1", "item", "item-1", 3, "reprioritize",
        idempotency_key="k1", callback_signed_scoped=True,
        deadline_set=True)


def _self_check() -> None:
    assert validate([_sound()]) == []
    assert validate([SteeringRequest("r2", "item")])
    print("bedside_steering_guard self-check OK")


if __name__ == "__main__":
    _self_check()
