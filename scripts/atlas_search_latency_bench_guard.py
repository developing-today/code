#!/usr/bin/env python3
"""Guard for #18632: Atlas search latency at fixed recall (A6).

Arms: monolith, service fan-out over Turso at 8/16/29/64 shards, and
D1 (naming its vector method). Recall from golden-311, held-out check
from heldout-nearexact-54, on a named corpus digest. Oracle: lowest
p95 among configurations with recall@10 at least the monolith's and
held-out recall no worse. Tables must recompute from raw samples;
cloud arms need approved credentials and a cost cap.
"""

import sys

REQUIRED_SHARDS = {8, 16, 29, 64}


def validate(record):
    findings = []
    if record.get("golden_set") != "golden-311":
        findings.append("recall set is not golden-311")
    if record.get("heldout_set") != "heldout-nearexact-54":
        findings.append("held-out set is not heldout-nearexact-54")
    if not record.get("corpus_digest"):
        findings.append("corpus digest not named")
    arms = record.get("arms") or []
    kinds = [a.get("kind") for a in arms]
    if "monolith" not in kinds:
        findings.append("monolith arm missing")
    shards = {a.get("shards") for a in arms if a.get("kind") == "fanout"}
    if shards != REQUIRED_SHARDS:
        findings.append(
            f"fan-out shard counts {sorted(s for s in shards if s)} != 8/16/29/64"
        )
    d1 = next((a for a in arms if a.get("kind") == "d1"), None)
    if d1 is None:
        findings.append("D1 arm missing")
    elif not d1.get("vector_method"):
        findings.append("D1 vector method not named")
    for arm in arms:
        label = arm.get("kind") or "?"
        if arm.get("p95_ms") is None or arm.get("recall_at_10") is None:
            findings.append(f"{label}: p95/recall@10 not measured")
        if arm.get("heldout_recall") is None:
            findings.append(f"{label}: held-out recall not measured")
        if not arm.get("raw_samples_shipped"):
            findings.append(f"{label}: raw samples not shipped for recompute")
        if arm.get("cloud") and not (
            arm.get("credentials_approved") and arm.get("cost_cap")
        ):
            findings.append(
                f"{label}: cloud arm without approved credentials and cost cap"
            )
    mono = next((a for a in arms if a.get("kind") == "monolith"), None)
    chosen = record.get("chosen")
    if chosen and mono:
        pick = next((a for a in arms if a.get("id") == chosen), None)
        if pick is None:
            findings.append("chosen configuration is not a measured arm")
        else:
            if (pick.get("recall_at_10") or 0) < (mono.get("recall_at_10") or 0):
                findings.append("chosen recall@10 below monolith")
            if (pick.get("heldout_recall") or 0) < (mono.get("heldout_recall") or 0):
                findings.append("chosen held-out recall worse than monolith")
            eligible = [
                a
                for a in arms
                if (a.get("recall_at_10") or 0) >= (mono.get("recall_at_10") or 0)
                and (a.get("heldout_recall") or 0) >= (mono.get("heldout_recall") or 0)
            ]
            if eligible and pick.get("p95_ms") != min(a["p95_ms"] for a in eligible):
                findings.append("chosen is not the lowest-p95 eligible arm")
    if not record.get("report_path"):
        findings.append("dated report under doc/ not named")
    return findings


def _arm(kind, p95, recall, heldout, **kw):
    arm = {
        "id": kw.pop("id", kind),
        "kind": kind,
        "p95_ms": p95,
        "recall_at_10": recall,
        "heldout_recall": heldout,
        "raw_samples_shipped": True,
    }
    arm.update(kw)
    return arm


def _good():
    return {
        "golden_set": "golden-311",
        "heldout_set": "heldout-nearexact-54",
        "corpus_digest": "sha256:deadbeef",
        "report_path": "doc/2026-12-24_atlas-a6/report.md",
        "arms": [
            _arm("monolith", 120, 0.80, 0.90),
            _arm("fanout", 150, 0.80, 0.90, id="fanout-8", shards=8),
            _arm("fanout", 110, 0.80, 0.90, id="fanout-16", shards=16),
            _arm("fanout", 95, 0.81, 0.91, id="fanout-29", shards=29),
            _arm("fanout", 130, 0.79, 0.89, id="fanout-64", shards=64),
            _arm(
                "d1",
                200,
                0.78,
                0.88,
                vector_method="vectorize",
                cloud=True,
                credentials_approved=True,
                cost_cap="usd-50",
            ),
        ],
        "chosen": "fanout-29",
    }


def main():
    assert validate(_good()) == []
    bad = _good()
    bad["chosen"] = "fanout-64"
    assert validate(bad), "below-monolith recall choice must be flagged"
    print("atlas_search_latency_bench_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
