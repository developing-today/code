#!/usr/bin/env python3
"""Validate the frozen-set, live-label, and queued-frontier reconciliation.

Command line contract: no arguments; reject arguments before filesystem access.
Oracle: exact set equality among frozen packets/live label rows and among
unbatched PRs/frontier task payloads; live outcome labels are one or a sourced
multi-label exception, and every packet is <=250 unique IDs.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

if len(sys.argv) != 1:
    raise SystemExit("usage: check-reconciliation.py")

ROOT = Path(__file__).resolve().parents[4]
SUPPLEMENTS = Path(__file__).resolve().parents[1]
PACKET_DIR = (
    ROOT / "doc/2026-11-24T00-47-16Z_audit_merged-pr-audit-lane4/supplements/packets"
)
FROZEN = json.loads((SUPPLEMENTS / "frozen-live-outcomes.json").read_text())
SUMMARY = json.loads((SUPPLEMENTS / "frontier-summary.json").read_text())
TASKS = json.loads((SUPPLEMENTS / "frontier-task-ids.json").read_text())
ENQUEUES = json.loads((SUPPLEMENTS / "enqueued-tasks.json").read_text())

frozen_packets = list(PACKET_DIR.glob("*-b[0-9]*.json"))
assert len(frozen_packets) == 24, len(frozen_packets)
assert FROZEN["batch_count"] == 24
batch_rows = {}
for batch in FROZEN["batches"]:
    key = (batch["repo"], batch["batch"])
    assert key not in batch_rows, key
    assert (
        batch["expected_unique_prs"]
        == batch["live_label_ledger_rows"]
        == len(batch["rows"])
    ), key
    ids = [row["pr"] for row in batch["rows"]]
    assert len(ids) == len(set(ids)), key
    assert not batch["live_label_missing_ids"], (key, batch["live_label_missing_ids"])
    assert all(
        row["label_status"] in ("exactly-one", "multi-label") for row in batch["rows"]
    ), key
    batch_rows[key] = set(ids)

# Fleet ledger is a separate 92-PR census slice, not another queued batch.
fleet = FROZEN["fleet_report"]
assert fleet["rows"] == fleet["unique_prs"] == 92
assert not fleet["live_label_mismatches"]

# The queued slices must be a disjoint exact cover of every unbatched ID.
expected_frontier = {
    repo: set(row["frontier_ids"]) for repo, row in SUMMARY["repos"].items()
}
packet_rows = {}
for task in TASKS["tasks"]:
    packet_path = ROOT / task["packet"]
    packet = json.loads(packet_path.read_text())
    repo = packet["payload"]["slice"]["repo"]
    ids = [int(number) for number in packet["payload"]["slice"]["pr_numbers"]]
    assert len(ids) == len(set(ids)) == task["pr_count"] <= 250, task
    packet_rows.setdefault(repo, []).append(set(ids))
    assert packet["dedupe_key"] == task["dedupe_key"]
    assert packet["payload"]["slice"]["parent_issue"] == 13879
for repo in expected_frontier:
    chunks = packet_rows.get(repo, [])
    union = set()
    for chunk in chunks:
        assert not (union & chunk), (
            f"overlap within {repo}: {sorted(union & chunk)[:10]}"
        )
        union.update(chunk)
    assert union == expected_frontier[repo], {
        "repo": repo,
        "missing": sorted(expected_frontier[repo] - union)[:20],
        "extra": sorted(union - expected_frontier[repo])[:20],
    }
assert TASKS["count"] == len(TASKS["tasks"]) == len(ENQUEUES["enqueues"]) == 36
assert (
    TASKS["total_pr_ids"] == sum(len(ids) for ids in expected_frontier.values()) == 8573
)
assert len({task["task_id"] for task in TASKS["tasks"]}) == 36
assert sum(row["pr_count"] for row in ENQUEUES["enqueues"]) == 8573
print(
    json.dumps(
        {
            "frozen_batches": 24,
            "frozen_live_label_rows": sum(
                len(batch["rows"]) for batch in FROZEN["batches"]
            ),
            "fleet_report_rows": fleet["rows"],
            "frontier_slices": TASKS["count"],
            "frontier_pr_ids": TASKS["total_pr_ids"],
            "frontier_set_equality": "pass",
        },
        indent=2,
    )
)
