#!/usr/bin/env python3
"""durable intent, external effect, readable receipts; expected effect count stays one.

Bounded guard slice for developing-today/code#22384 (lane PT,
2026-12-24). validate(record) returns named findings; empty means
the record satisfies every invariant stated on the issue.
The umbrella issue stays open for its live remainder.
"""

import sys


def _ok_0(v):
    return v is True


def _ok_1(v):
    return v is True


def _ok_2(v):
    return v == 1


def _ok_3(v):
    return v is True


def _ok_4(v):
    return v is True


def _ok_5(v):
    return v is True


def _ok_6(v):
    return v is True


def _ok_7(v):
    return v is True


def validate(record):
    findings = []
    if not _ok_0(record.get("durable_intent")):
        findings.append("command produces a durable intent before the effect")
    if not _ok_1(record.get("receipts_readable")):
        findings.append("receipts separately readable after interruption")
    if not _ok_2(record.get("expected_effect_count")):
        findings.append(
            "expected effect count stays one after lost response and grant change"
        )
    if not _ok_3(record.get("lost_response_handled")):
        findings.append("lost response does not trigger a second effect")
    if not _ok_4(record.get("grant_change_handled")):
        findings.append("grant change mid-effect is accounted for")
    if not _ok_5(record.get("no_idempotency_uncertainty")):
        findings.append(
            "providers without idempotency report uncertainty, never false success"
        )
    if not _ok_6(record.get("inventory_updated")):
        findings.append("inventory entry updated in the same pass")
    if not _ok_7(record.get("retry_contract_unblocked")):
        findings.append("retry contract adoption unblocked by the model")
    return findings


GOOD = {
    "durable_intent": True,
    "receipts_readable": True,
    "expected_effect_count": 1,
    "lost_response_handled": True,
    "grant_change_handled": True,
    "no_idempotency_uncertainty": True,
    "inventory_updated": True,
    "retry_contract_unblocked": True,
}


def _self_check():
    assert validate(GOOD) == [], validate(GOOD)
    for key in GOOD:
        broken = dict(GOOD)
        broken[key] = None
        assert validate(broken), key
    print("interrupted_effect_authority_guard: self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
