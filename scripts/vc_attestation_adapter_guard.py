#!/usr/bin/env python3
"""Capability-boundary adapter for external VC 2.0 / SD-JWT attestations.

Bounded guard slice for developing-today/code#22965 (lane PJ,
2026-12-24). External W3C VC 2.0 / IETF SD-JWT attestations are
verified offline (holder key-binding, cached status lists) strictly
at admission boundaries to mint scoped local capabilities, while
internal authorization stays capability-first.
validate(record) returns named findings; empty means satisfied.
"""

import sys

FORMATS = {"vc-2.0", "sd-jwt"}


def validate(record):
    f = []
    if set(record.get("formats") or []) != FORMATS:
        f.append("both W3C VC 2.0 and IETF SD-JWT attestations are accepted")
    if record.get("verification") != "offline":
        f.append("attestations verify offline at the boundary")
    if record.get("holder_key_binding") is not True:
        f.append("holder key-binding is required, bearer presentation refused")
    age = record.get("status_list_max_age_hours")
    if not (isinstance(age, (int, float)) and 0 < age <= 24):
        f.append("cached status lists are at most 24h old")
    if record.get("boundary") != "admission-only":
        f.append("external attestations are checked strictly at admission boundaries")
    cap = record.get("minted_capability") or {}
    if not cap.get("scope"):
        f.append("minted local capability is scoped")
    ttl = cap.get("ttl_hours")
    if not (isinstance(ttl, (int, float)) and 0 < ttl <= 24):
        f.append("minted local capability expires within 24h")
    if record.get("internal_authorization") != "capability-first":
        f.append("internal authorization stays capability-first, no VC checks inside")
    if record.get("selective_disclosure_minimal") is not True:
        f.append("SD-JWT disclosure requests only the claims admission needs")
    if record.get("revoked_status_refused") is not True:
        f.append("revoked/suspended status refuses admission")
    return f


GOOD = {
    "formats": ["vc-2.0", "sd-jwt"],
    "verification": "offline",
    "holder_key_binding": True,
    "status_list_max_age_hours": 12,
    "boundary": "admission-only",
    "minted_capability": {"scope": "space:join", "ttl_hours": 4},
    "internal_authorization": "capability-first",
    "selective_disclosure_minimal": True,
    "revoked_status_refused": True,
}


def _self_check():
    assert validate(GOOD) == [], validate(GOOD)
    for key in GOOD:
        broken = dict(GOOD)
        broken[key] = None
        assert validate(broken), key
    print("vc_attestation_adapter_guard: self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
