#!/usr/bin/env python3
"""Guard for steward-ledger queue-health figures (code#4921).

Queue-health figures recorded in the pool steward ledger require two
agreeing on-disk reads before recording: single tool deliveries have
repeatedly been fabricated, truncated, or carried over from a prior
run's probe file, forcing append-only corrections. A figure from one
read, from an interim mid-run summary, or from two reads of the same
file is not evidence; disagreeing reads are recorded as disagreement,
never averaged into a fact; corrections append and reference the
original entry, never rewrite it.
"""

from __future__ import annotations


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    entries = record.get("entries") or []
    if not entries:
        findings.append("no ledger entries recorded")
    seen_ids: set = set()
    for entry in entries:
        eid = entry.get("id", "?")
        if eid in seen_ids:
            findings.append(f"duplicate ledger entry id {eid}")
        seen_ids.add(eid)
        reads = entry.get("reads") or []
        if entry.get("kind") == "correction":
            if not entry.get("corrects"):
                findings.append(
                    f"correction {eid} does not reference the original entry"
                )
            if entry.get("rewrites_original"):
                findings.append(
                    f"correction {eid} rewrites the original instead of appending"
                )
            continue
        if len(reads) < 2:
            findings.append(f"entry {eid} recorded from fewer than two reads")
            continue
        sources = [r.get("source") for r in reads]
        if len(set(sources)) < 2:
            findings.append(f"entry {eid} reads are not independent on-disk sources")
        for read in reads:
            if not read.get("on_disk"):
                findings.append(
                    f"entry {eid} read from {read.get('source', '?')} is not an on-disk read"
                )
            if read.get("interim_summary"):
                findings.append(
                    f"entry {eid} figure taken from an interim mid-run summary"
                )
            if read.get("carried_over"):
                findings.append(
                    f"entry {eid} figure carried over from a prior run probe file"
                )
        values = [r.get("value") for r in reads]
        if len(set(map(str, values))) > 1 and entry.get("recorded_as_fact"):
            findings.append(f"entry {eid} disagreeing reads recorded as fact")
        if len(set(map(str, values))) == 1 and entry.get("recorded_value") != values[0]:
            findings.append(
                f"entry {eid} recorded value differs from the agreeing reads"
            )
        windows = {r.get("window") for r in reads}
        if len(windows) > 1:
            findings.append(f"entry {eid} reads span different windows")
    return findings


def _self_check() -> None:
    good = {
        "entries": [
            {
                "id": "e1",
                "recorded_as_fact": True,
                "recorded_value": 42,
                "reads": [
                    {
                        "source": "queue.db",
                        "on_disk": True,
                        "value": 42,
                        "window": "w1",
                    },
                    {
                        "source": "probe.json",
                        "on_disk": True,
                        "value": 42,
                        "window": "w1",
                    },
                ],
            }
        ]
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("steward_ledger_two_read_guard self-check OK")


if __name__ == "__main__":
    _self_check()
