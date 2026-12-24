#!/usr/bin/env python3
"""Grant-lifecycle safety gate (#2723).

Pure decision core for the grant lifecycle follow-on.  Its central
rule is the spec's hard rule: no grant may enter Active before the
clawback/debt engine exists to claw it back.  Registration,
attestation idempotency, and clawback arithmetic fail closed when a
required decision or record is absent; silently defaulting an open
parameter is treated as a finding, not a convenience.
"""

from __future__ import annotations

import sys

STATES = ("Presented", "Rejected", "PendingHold", "Active", "Revoked", "ClawedBack")
TRANSITIONS = {
    "Presented": {"Rejected", "PendingHold"},
    "Rejected": set(),
    "PendingHold": {"Rejected", "Active", "Revoked"},
    "Active": {"Revoked", "ClawedBack"},
    "Revoked": {"ClawedBack"},
    "ClawedBack": set(),
}
ATTESTATION_EVENTS = ("refund", "chargeback", "publisher_revocation")


def registration_decision(
    *, fingerprint_seen: bool, publisher_revoked: bool, window_config: dict | None
) -> dict:
    """One grant per fingerprint; revoked or unconfigured sources reject."""
    if fingerprint_seen:
        return {"state": "Rejected", "reason": "fingerprint already registered"}
    if publisher_revoked:
        return {"state": "Rejected", "reason": "publisher key is revoked"}
    if not window_config or not isinstance(window_config.get("hold_seconds"), int):
        return {"state": "Rejected", "reason": "grant-source window is not configured"}
    if window_config["hold_seconds"] < 0:
        return {"state": "Rejected", "reason": "hold window must be non-negative"}
    return {
        "state": "PendingHold",
        "reason": "register a pending hold with the source window snapshotted",
        "window_snapshot": dict(window_config),
    }


def validate_transition(current: str, target: str, context: dict) -> list[str]:
    findings: list[str] = []
    if current not in STATES or target not in STATES:
        return [f"unknown grant state transition {current!r} -> {target!r}"]
    if target not in TRANSITIONS[current]:
        findings.append(f"transition {current} -> {target} is not permitted")
    if target == "Active":
        if not context.get("clawback_engine_ready"):
            findings.append("Active is disabled until the clawback/debt engine exists")
        if not context.get("pending_transfer_posted"):
            findings.append("pending transfer has not posted cleanly")
        if not context.get("revocation_policy_snapshot"):
            findings.append("revocation-policy snapshot is missing")
        required = set(context.get("required_open_parameters") or {"OP-2"})
        resolved = set(context.get("resolved_open_parameters") or set())
        missing = sorted(required - resolved)
        if missing:
            findings.append(f"unresolved open parameters: {missing}")
    if target == "ClawedBack" and not context.get("clawback_recorded"):
        findings.append("clawback must be recorded before ClawedBack")
    return findings


def attestation_decision(
    *,
    authenticated: bool,
    event_type: str,
    source: str,
    external_ref: str,
    seen: set[tuple[str, str]],
) -> dict:
    """Authenticated, idempotent external-event intake."""
    if not authenticated:
        return {
            "accepted": False,
            "duplicate": False,
            "reason": "unauthenticated source",
        }
    if event_type not in ATTESTATION_EVENTS:
        return {"accepted": False, "duplicate": False, "reason": "unknown event type"}
    if not source.strip() or not external_ref.strip():
        return {"accepted": False, "duplicate": False, "reason": "source/ref required"}
    key = (source, external_ref)
    if key in seen:
        return {"accepted": True, "duplicate": True, "reason": "already applied"}
    action = {
        "refund": "void_or_clawback",
        "chargeback": "clawback_and_debt",
        "publisher_revocation": "revoke_unactivated_grants",
    }[event_type]
    return {"accepted": True, "duplicate": False, "action": action, "key": key}


def clawback_plan(
    *, amount_outstanding: int, available_balance: int, existing_debt: int = 0
) -> dict:
    """Partial clawback first; any shortfall becomes explicit debt."""
    for name, value in (
        ("amount_outstanding", amount_outstanding),
        ("available_balance", available_balance),
        ("existing_debt", existing_debt),
    ):
        if not isinstance(value, int) or isinstance(value, bool) or value < 0:
            raise ValueError(f"{name} must be a non-negative integer")
    recovered = min(amount_outstanding, available_balance)
    shortfall = amount_outstanding - recovered
    return {
        "recovered_now": recovered,
        "shortfall": shortfall,
        "debt_after": existing_debt + shortfall,
        "suspend_new_grants": shortfall > 0,
        "offset_order": "fifo" if shortfall else "none",
    }


def fifo_offsets(debts: list[dict], payment: int) -> list[dict]:
    """Apply a payment to oldest debt records first, without mutation."""
    if not isinstance(payment, int) or isinstance(payment, bool) or payment < 0:
        raise ValueError("payment must be a non-negative integer")
    remaining = payment
    result: list[dict] = []
    for debt in sorted(debts, key=lambda item: item["created_order"]):
        amount = debt["amount"]
        applied = min(amount, remaining)
        remaining -= applied
        result.append({**debt, "applied": applied, "remaining": amount - applied})
    return result


def main() -> int:
    assert (
        registration_decision(
            fingerprint_seen=False,
            publisher_revoked=False,
            window_config={"hold_seconds": 3600},
        )["state"]
        == "PendingHold"
    )
    blocked = validate_transition("PendingHold", "Active", {})
    assert any("clawback/debt" in item for item in blocked)
    assert clawback_plan(amount_outstanding=10, available_balance=4)["debt_after"] == 6
    print("grant_lifecycle_gate self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
