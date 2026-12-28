#!/usr/bin/env python3
"""RFC 9498 blinded-key namespace / DNSSEC rollover / UTS39 skeleton guard (#22866).

Bounded slice: pure validation core for the named invariants.
Live/host wiring stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class Record:
    name: str
    blinded_key_lookup: bool = True
    query_privacy: bool = True
    dual_signed_overlap: bool = True
    skeleton_check_register: bool = True
    skeleton_check_display: bool = True
    confusable_rejected: bool = True
    dnssec_validated: bool = True
    overlap_too_short: bool = False
    overlap_ttl_multiple: float = 2.0


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        if not it.blinded_key_lookup:
            f.append(f"{p} zone lookup not blinded-key (RFC 9498)")
        if not it.query_privacy:
            f.append(f"{p} hub can observe plaintext petname query")
        if not it.dual_signed_overlap:
            f.append(f"{p} zone-key rollover lacks dual-signed overlap")
        if not it.skeleton_check_register:
            f.append(f"{p} UTS #39 skeleton() not checked at registration")
        if not it.skeleton_check_display:
            f.append(f"{p} UTS #39 skeleton() not checked at UI display")
        if not it.confusable_rejected:
            f.append(f"{p} skeleton-confusable name not rejected")
        if not it.dnssec_validated:
            f.append(f"{p} zone records not DNSSEC-validated")
        if it.overlap_ttl_multiple < 2.0:
            f.append(f"{p} dual-signed overlap < 2*max_ttl")
    return f


def _self_check():
    assert validate([Record("a")]) == []
    assert validate([Record("a", blinded_key_lookup=False)])
    assert validate([Record("a", overlap_ttl_multiple=1.0)])
    print("blinded_key_namespace_guard self-check OK")


if __name__ == "__main__":
    _self_check()
