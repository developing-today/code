#!/usr/bin/env python3
"""Hot-world fan-out curve guard before raising the 256 cap (#22839).

Bounded slice: a cap above 256 active capabilities needs a complete
64/128/256-member sustained-input curve (fan-out latency percentiles
and batched-append throughput) measured at one commit on one host
class. Live benchmarking stays open.
"""

from __future__ import annotations

import sys

REQUIRED_MEMBERS = (64, 128, 256)
CURRENT_CAP = 256


def validate_curve(records: list[dict], proposed_cap: int) -> list[str]:
    findings: list[str] = []
    by_members: dict[int, dict] = {}
    for rec in records:
        members = rec.get("members")
        if members in by_members:
            findings.append(f"duplicate measurement for {members} members")
        by_members[members] = rec
    for members in REQUIRED_MEMBERS:
        if members not in by_members:
            findings.append(f"missing {members}-member measurement")
    commits = {r.get("commit") for r in records}
    if len(commits) > 1 or None in commits:
        findings.append("curve must be measured at one named commit")
    hosts = {r.get("host_class") for r in records}
    if len(hosts) > 1 or None in hosts:
        findings.append("curve must be measured on one named host class")
    for members, rec in sorted(by_members.items(), key=lambda kv: str(kv[0])):
        if not rec.get("sustained_input"):
            findings.append(f"{members}-member run was not sustained-input")
        p50, p95, p99 = rec.get("p50_ms"), rec.get("p95_ms"), rec.get("p99_ms")
        if not all(
            isinstance(v, (int, float)) and not isinstance(v, bool) and v > 0
            for v in (p50, p95, p99)
        ):
            findings.append(
                f"{members}-member latency percentiles missing/non-positive"
            )
        elif not p50 <= p95 <= p99:
            findings.append(
                f"{members}-member percentiles not monotone: "
                f"p50={p50} p95={p95} p99={p99}"
            )
        batch = rec.get("batched_append_per_sec")
        if not isinstance(batch, (int, float)) or isinstance(batch, bool) or batch <= 0:
            findings.append(
                f"{members}-member batched-append throughput missing/non-positive"
            )
        if not rec.get("batch_size") or rec["batch_size"] < 2:
            findings.append(
                f"{members}-member append was not batched (batch_size >= 2)"
            )
    if proposed_cap > CURRENT_CAP and findings:
        findings.append(f"raising cap to {proposed_cap} refused: curve incomplete")
    if proposed_cap <= 0:
        findings.append("proposed cap must be positive")
    return findings


def _record(members: int) -> dict:
    return {
        "members": members,
        "commit": "abc123",
        "host_class": "host-a",
        "sustained_input": True,
        "p50_ms": members / 10,
        "p95_ms": members / 5,
        "p99_ms": members / 2,
        "batched_append_per_sec": 1000.0,
        "batch_size": 32,
    }


def _self_check() -> int:
    curve = [_record(m) for m in REQUIRED_MEMBERS]
    assert validate_curve(curve, 512) == []
    assert validate_curve(curve[:2], 512)
    assert validate_curve(curve, CURRENT_CAP) == []
    print("hot_world_fanout_curve_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
