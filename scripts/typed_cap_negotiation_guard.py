#!/usr/bin/env python3
"""Capability negotiation guard for typed RocCap profiles (#26114).

Profile versioning, alias sunsets, and the stringly-typed migration
ratchet were pinned by earlier lanes; this core judges negotiation:
granted caps are a subset of requested caps, unknown caps are denied
explicitly rather than silently dropped or granted, a required cap
that is neither granted nor denied is named, dropping optional caps
is a downgrade that must be acknowledged, and the profile version
must be one the host supports. Pure stdlib.
"""

from __future__ import annotations
from collections import Counter


def check_negotiation(
    requested,
    granted,
    known,
    denied=(),
    required=(),
    downgrade_ack=False,
    profile_version=None,
    supported_versions=(1, 2, 3),
):
    findings = []
    req = list(requested)
    gra = set(granted)
    kno = set(known)
    den = set(denied)
    reqd = set(required)
    for cap, count in sorted(Counter(req).items()):
        if count > 1:
            findings.append(f"duplicate-request:{cap}")
    req_set = set(req)
    for cap in sorted(gra - req_set):
        findings.append(f"granted-not-requested:{cap}")
    for cap in sorted(gra - kno):
        findings.append(f"unknown-cap-granted:{cap}")
    for cap in sorted((req_set - kno) - den):
        findings.append(f"unknown-cap-not-denied:{cap}")
    for cap in sorted((reqd & req_set) - gra - den):
        findings.append(f"required-cap-silently-dropped:{cap}")
    dropped = (req_set - gra - den) - reqd
    if dropped and not downgrade_ack:
        findings.append("downgrade-not-acknowledged:" + ",".join(sorted(dropped)))
    for cap in sorted(den & gra):
        findings.append(f"cap-both-granted-and-denied:{cap}")
    if profile_version is not None and profile_version not in supported_versions:
        findings.append(f"unsupported-profile-version:{profile_version}")
    return sorted(set(findings))


def _self_check():
    ok = check_negotiation(
        ["fs.read", "net.http"],
        ["fs.read"],
        {"fs.read", "net.http"},
        downgrade_ack=True,
        profile_version=2,
    )
    assert ok == []
    bad = check_negotiation(["fs.read"], ["fs.write"], {"fs.read", "fs.write"})
    assert "granted-not-requested:fs.write" in bad
    print("typed_cap_negotiation_guard self-check ok")


if __name__ == "__main__":
    _self_check()
