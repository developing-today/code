#!/usr/bin/env python3
"""serve-proxy stream mapping, priority scheduling, typed-PING keepalive, resumption.

Bounded guard slice for developing-today/code#22390 (lane PT,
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
    return v is True


def _ok_3(v):
    return v is True


def _ok_4(v):
    return v is True


def _ok_5(v):
    return v is True


def _ok_6(v):
    return v == 2056


def _ok_7(v):
    return v is False


def validate(record):
    findings = []
    if not _ok_0(record.get("stream_mapping")):
        findings.append("broker-side stream mapping declared")
    if not _ok_1(record.get("priority_scheduling")):
        findings.append("priority scheduling declared with bounded starvation")
    if not _ok_2(record.get("keepalive_typed_ping")):
        findings.append("keepalive uses typed PING frames")
    if not _ok_3(record.get("resumption")):
        findings.append("session resumption declared")
    if not _ok_4(record.get("codec_legs_landed")):
        findings.append("serve-proxy codec and legs landed before later slices")
    if not _ok_5(record.get("inventory_updated")):
        findings.append("inventory entry updated in the same pass")
    if not _ok_6(record.get("programme_epic")):
        findings.append("programme epic #2056 linked")
    if not _ok_7(record.get("broker_complete_claimed")):
        findings.append("complete broker not claimed before slices land")
    return findings


GOOD = {
    "stream_mapping": True,
    "priority_scheduling": True,
    "keepalive_typed_ping": True,
    "resumption": True,
    "codec_legs_landed": True,
    "inventory_updated": True,
    "programme_epic": 2056,
    "broker_complete_claimed": False,
}


def _self_check():
    assert validate(GOOD) == [], validate(GOOD)
    for key in GOOD:
        broken = dict(GOOD)
        broken[key] = None
        assert validate(broken), key
    print("serve_proxy_later_slices_guard: self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
