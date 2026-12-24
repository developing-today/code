#!/usr/bin/env python3
"""Bedside guest claim guard (#11754, BA-W01 L5).

Attach a guest store to an account only with proof of
possession, a preview, collision handling, atomic rollback
and an audit event; link sign-ins only with proof of both
identities — never auto-linked by email match alone.
Pure decision core; live wiring stays with the umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class GuestClaim:
    claim_id: str
    guest_store_id: str = "guest-1"
    account_id: str = "acct-1"
    proof_of_possession: bool = True
    preview_shown: bool = True
    collision_handled: bool = True
    atomic: bool = True
    rollback_on_failure: bool = True
    audit_event: bool = True
    link_signins: bool = False
    proof_of_both_identities: bool = False
    auto_link_by_email: bool = False


def validate(claims) -> list:
    findings = []
    seen_stores = set()
    for c in claims:
        if not c.guest_store_id.strip() \
                or not c.account_id.strip():
            findings.append(
                f"{c.claim_id}: guest store and account "
                f"must both be named")
        if c.guest_store_id == c.account_id:
            findings.append(
                f"{c.claim_id}: guest store cannot claim "
                f"into itself")
        if c.guest_store_id in seen_stores:
            findings.append(
                f"{c.claim_id}: guest store "
                f"{c.guest_store_id!r} already claimed; "
                f"a second claim is a collision, not a "
                f"re-attach")
        seen_stores.add(c.guest_store_id)
        if not c.proof_of_possession:
            findings.append(
                f"{c.claim_id}: attach needs proof of "
                f"possession of the guest store")
        if not c.preview_shown:
            findings.append(
                f"{c.claim_id}: claim preview must be "
                f"shown before attach")
        if not c.collision_handled:
            findings.append(
                f"{c.claim_id}: collisions with existing "
                f"account data must be handled explicitly")
        if not c.atomic or not c.rollback_on_failure:
            findings.append(
                f"{c.claim_id}: attach is atomic with "
                f"rollback on failure, never partial")
        if not c.audit_event:
            findings.append(
                f"{c.claim_id}: claim must emit an "
                f"audit event")
        if c.auto_link_by_email:
            findings.append(
                f"{c.claim_id}: sign-ins are never "
                f"auto-linked by email match alone")
        if c.link_signins and not c.proof_of_both_identities:
            findings.append(
                f"{c.claim_id}: linking sign-ins needs "
                f"proof of both identities")
    return findings


def _self_check() -> None:
    assert validate([GuestClaim("c1")]) == []
    assert validate([GuestClaim(
        "c2", proof_of_possession=False)])
    print("bedside_guest_claim_guard self-check OK")


if __name__ == "__main__":
    _self_check()
