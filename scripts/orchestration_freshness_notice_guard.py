#!/usr/bin/env python3
"""Guard for orchestration-pass freshness notices (code#5715).

The owner-managed orchestration-pass publishes a source freshness
invalidation only after it has durably committed its verified source
changes: never before the commit, never for a failed or rolled-back
pass, and never from a non-owner producer. Each notice names its
source, the durable commit it follows, and a dedupe key so replays
do not re-invalidate. The #2155 ownership gate stays intact: this
guard records the contract, it does not move the scheduler.
"""

from __future__ import annotations


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    notices = record.get("notices") or []
    if not notices:
        findings.append("no freshness notices recorded")
    seen_keys: set = set()
    for notice in notices:
        nid = notice.get("id", "?")
        if not notice.get("source"):
            findings.append(f"notice {nid} does not name its source")
        if notice.get("producer") != "orchestration-pass":
            findings.append(
                f"notice {nid} published by non-owner producer {notice.get('producer', '?')}"
            )
        if not notice.get("commit_sha"):
            findings.append(f"notice {nid} has no durable commit reference")
        if not notice.get("commit_durable"):
            findings.append(f"notice {nid} published before the commit was durable")
        commit_at, notice_at = notice.get("commit_at"), notice.get("published_at")
        if commit_at and notice_at and notice_at < commit_at:
            findings.append(f"notice {nid} published before its commit")
        if notice.get("pass_outcome") in ("failed", "rolled_back"):
            findings.append(
                f"notice {nid} published for a {notice['pass_outcome']} pass"
            )
        if not notice.get("changes_verified"):
            findings.append(f"notice {nid} covers unverified source changes")
        key = notice.get("dedupe_key")
        if not key:
            findings.append(f"notice {nid} has no dedupe key")
        elif key in seen_keys:
            findings.append(f"notice {nid} duplicates dedupe key {key}")
        seen_keys.add(key)
        if notice.get("edits_external_scheduler"):
            findings.append(f"notice {nid} edits the external scheduler configuration")
    return findings


def _self_check() -> None:
    good = {
        "notices": [
            {
                "id": "n1",
                "source": "pm-stack",
                "producer": "orchestration-pass",
                "commit_sha": "abc123",
                "commit_durable": True,
                "commit_at": 100,
                "published_at": 110,
                "pass_outcome": "committed",
                "changes_verified": True,
                "dedupe_key": "pm-stack:abc123",
            }
        ]
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("orchestration_freshness_notice_guard self-check OK")


if __name__ == "__main__":
    _self_check()
