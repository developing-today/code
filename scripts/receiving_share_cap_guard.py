#!/usr/bin/env python3
"""Guard for #22383: receiving-side serving caps for public shares
(#5800 section 5). The reader enforces its own caps at snapshot-chunk
and update boundaries; an oversized share is refused or paused with a
recorded position, never silently accepted whole."""

from __future__ import annotations


def check_receipts(receipts: list[dict]) -> list[str]:
    findings: list[str] = []
    seen: set = set()
    for r in receipts:
        sid = r.get("share_id")
        if sid in seen:
            findings.append(f"duplicate share receipt {sid!r}")
        seen.add(sid)
        cap = r.get("cap_bytes")
        if not isinstance(cap, (int, float)) or cap <= 0:
            findings.append(f"share {sid!r} receiving cap missing")
            cap = None
        total = r.get("total_bytes")
        if total is None:
            findings.append(f"share {sid!r} size unknown at receipt")
        elif (
            cap is not None
            and total > cap
            and r.get("disposition") not in ("refused", "paused")
        ):
            findings.append(
                f"share {sid!r} {total}B over cap {cap}B was {r.get('disposition')!r}"
            )
        if r.get("disposition") == "paused" and r.get("paused_position") is None:
            findings.append(f"share {sid!r} paused without recorded transfer position")
        for boundary in ("chunk", "update"):
            if not r.get(f"{boundary}_boundary_checked"):
                findings.append(
                    f"share {sid!r} cap not enforced at {boundary} boundary"
                )
        if r.get("disposition") not in ("accepted", "refused", "paused"):
            findings.append(
                f"share {sid!r} unknown disposition {r.get('disposition')!r}"
            )
    return findings


def _self_check() -> None:
    good = [
        {
            "share_id": "s1",
            "cap_bytes": 100,
            "total_bytes": 50,
            "disposition": "accepted",
            "chunk_boundary_checked": True,
            "update_boundary_checked": True,
        },
        {
            "share_id": "s2",
            "cap_bytes": 100,
            "total_bytes": 500,
            "disposition": "paused",
            "paused_position": 100,
            "chunk_boundary_checked": True,
            "update_boundary_checked": True,
        },
    ]
    assert check_receipts(good) == [], check_receipts(good)
    bad = [dict(good[1], disposition="accepted")]
    assert check_receipts(bad), "over-cap accepted share must be flagged"


if __name__ == "__main__":
    _self_check()
    print("receiving_share_cap_guard self-check ok")
