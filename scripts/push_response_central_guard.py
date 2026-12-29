#!/usr/bin/env python3
"""Guard for central push-response handling (#14084).

One push system: responses are handled centrally, every endpoint class
is registered once, expired subscriptions are pruned, a single VAPID
identity signs, and a response never applies twice.
"""

from __future__ import annotations

ENDPOINT_CLASSES = {"android", "web", "ios"}


def check_push(record: dict) -> list[str]:
    findings: list[str] = []
    if record.get("response_handler") != "central":
        findings.append("push responses are not handled centrally")
    classes = set(record.get("endpoint_classes") or ())
    missing = ENDPOINT_CLASSES - classes
    if missing:
        findings.append(f"endpoint classes unregistered: {sorted(missing)}")
    if len(record.get("vapid_identities") or ()) != 1:
        findings.append("exactly one VAPID identity must sign")
    seen: set[str] = set()
    for resp in record.get("responses") or ():
        key = resp.get("dedupe_key")
        if key in seen:
            findings.append(f"push response {key} applied twice")
        seen.add(key)
        if resp.get("subscription_expired") and not resp.get("pruned"):
            findings.append(f"expired subscription for {key} not pruned")
    if (record.get("senders") or 0) != 1:
        findings.append("exactly one push sender may exist")
    return findings


def _good() -> dict:
    return {
        "response_handler": "central",
        "endpoint_classes": ["android", "web", "ios"],
        "vapid_identities": ["v1"],
        "responses": [{"dedupe_key": "k1", "subscription_expired": False}],
        "senders": 1,
    }


if __name__ == "__main__":
    assert check_push(_good()) == []
    print("push_response_central_guard self-check OK")
