#!/usr/bin/env python3
"""Golden-311 eval parity gate (issue #14131, atlas #5670 criterion 3).

The harness must run from its in-repo home against the frozen corpus
(101,471 chunks) and the 311 golden queries, and its headline
metrics are compared with the Gate B parity numbers (py-scan
delta-hits 0, delta-MRR +0.0016 vs rs-scan).  This core judges a run
record: wrong fingerprint/query count is not parity evidence, a run
during the index rewrite waits rather than posting a degraded
number, and a mismatch beyond tolerance is accepted only with an
analysis attached -- never silently.
"""

from __future__ import annotations

FROZEN_CHUNKS = 101471
GOLDEN_QUERIES = 311
GATE_B_DELTA_HITS = 0
GATE_B_DELTA_MRR = 0.0016
MRR_TOLERANCE = 0.002


def evaluate(record):
    """Return {verdict: parity|wait|mismatch|rejected, reasons}."""
    if not isinstance(record, dict) or not record:
        return {"verdict": "rejected", "reasons": ["no run record"]}
    if record.get("index_rewrite_running") is True:
        return {
            "verdict": "wait",
            "reasons": [
                "index rewrite in flight: wait, do not post "
                "a degraded number as parity evidence"
            ],
        }
    reasons = []
    if record.get("corpus_chunks") != FROZEN_CHUNKS:
        reasons.append(
            f"corpus fingerprint {record.get('corpus_chunks')!r} "
            f"!= frozen {FROZEN_CHUNKS}"
        )
    if record.get("queries") != GOLDEN_QUERIES:
        reasons.append(f"queries {record.get('queries')!r} != {GOLDEN_QUERIES}")
    if record.get("mode") != "fts":
        reasons.append(f"mode {record.get('mode')!r} != 'fts'")
    if record.get("ran_from") != "pkgs/atlas-search/eval":
        reasons.append("harness did not run from its in-repo home")
    dh, dm = record.get("delta_hits"), record.get("delta_mrr")
    if not isinstance(dh, int) or not isinstance(dm, (int, float)):
        reasons.append("delta_hits/delta_mrr not recorded")
    if reasons:
        return {"verdict": "rejected", "reasons": reasons}
    if dh == GATE_B_DELTA_HITS and abs(dm - GATE_B_DELTA_MRR) <= MRR_TOLERANCE:
        return {
            "verdict": "parity",
            "reasons": [
                f"delta_hits={dh}, delta_mrr={dm:+.4f} within "
                f"tolerance of Gate B (+0.0016)"
            ],
        }
    if not record.get("mismatch_analysis"):
        return {
            "verdict": "mismatch",
            "reasons": [
                f"delta_hits={dh}, delta_mrr={dm:+.4f} vs Gate B; "
                "mismatch analysis required, not silent acceptance"
            ],
        }
    return {
        "verdict": "mismatch",
        "reasons": [
            f"delta_hits={dh}, delta_mrr={dm:+.4f} vs Gate B; analysis attached"
        ],
    }


def _good(**over):
    rec = {
        "corpus_chunks": FROZEN_CHUNKS,
        "queries": GOLDEN_QUERIES,
        "mode": "fts",
        "ran_from": "pkgs/atlas-search/eval",
        "delta_hits": 0,
        "delta_mrr": 0.0016,
        "index_rewrite_running": False,
    }
    rec.update(over)
    return rec


def self_check():
    assert evaluate(_good())["verdict"] == "parity"
    assert evaluate(_good(index_rewrite_running=True))["verdict"] == "wait"
    assert evaluate(_good(delta_hits=-3))["verdict"] == "mismatch"
    assert evaluate(_good(corpus_chunks=999))["verdict"] == "rejected"
    print("golden311_parity_gate self-check ok")


if __name__ == "__main__":
    self_check()
