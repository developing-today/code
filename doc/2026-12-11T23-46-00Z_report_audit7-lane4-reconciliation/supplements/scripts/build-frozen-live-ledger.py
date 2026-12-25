#!/usr/bin/env python3
"""Build per-PR frozen-batch rows from packet IDs and live fleet-gh labels.

Command line contract: no arguments; reject arguments before filesystem access.
"""

from __future__ import annotations

import json
import sys
from collections import Counter
from pathlib import Path

if len(sys.argv) != 1:
    raise SystemExit("usage: build-frozen-live-ledger.py")

ROOT = Path(__file__).resolve().parents[4]
SUPPLEMENTS = Path(__file__).resolve().parents[1]
RAW = SUPPLEMENTS / "github-search"
PACKET_DIR = (
    ROOT / "doc/2026-11-24T00-47-16Z_audit_merged-pr-audit-lane4/supplements/packets"
)
BATCH_INDEX = json.loads((SUPPLEMENTS / "frozen-batch-inventory.json").read_text())
SUMMARY = json.loads((SUPPLEMENTS / "frontier-summary.json").read_text())

by_repo: dict[str, dict[int, dict]] = {}
for repo in (
    "developing-today/code",
    "developing-today-forks/opencode",
    "developing-today-forks/openchamber",
    "dezren39/fleet",
):
    records = {}
    for path in (RAW / repo.replace("/", "__")).glob("*.json"):
        if "-readbacks" in path.name:
            continue
        data = json.loads(path.read_text())
        for item in data.get("items", []):
            records[int(item["number"])] = item
    by_repo[repo] = records

# Search indexing omitted one frozen PR; direct Fleet API readback is the primary source.
for filename in ("pr-11276.json", "pr-11991-after.json"):
    path = SUPPLEMENTS / "source" / filename
    if path.exists():
        item = json.loads(path.read_text())
        repo = "developing-today/code"
        by_repo[repo][int(item["number"])] = item

batch_index_by_key = {
    f"{row['repo']}:{row['batch']}": row for row in BATCH_INDEX["batches"]
}

batches = []
for packet_path in sorted(PACKET_DIR.glob("*-b[0-9]*.json")):
    packet = json.loads(packet_path.read_text())
    repo = packet["payload"]["slice"]["repo"]
    batch = int(packet["payload"]["slice"]["batch"])
    key = f"{repo}:{batch}"
    source = batch_index_by_key[key]
    expected = [int(n) for n in packet["payload"]["slice"]["pr_numbers"]]
    duplicates = Counter(expected)
    rows = []
    for number in sorted(set(expected)):
        item = by_repo[repo].get(number)
        labels = [label["name"] for label in (item or {}).get("labels", [])]
        outcomes = sorted(label for label in labels if label.startswith("audit:"))
        rows.append(
            {
                "pr": number,
                "audit_labels": outcomes,
                "label_status": "exactly-one"
                if len(outcomes) == 1
                else "multi-label"
                if len(outcomes) > 1
                else "missing",
                "found_in_live_search_or_direct_read": item is not None,
                "payload_occurrences": duplicates[number],
            }
        )
    status = Counter(row["label_status"] for row in rows)
    batches.append(
        {
            "repo": repo,
            "batch": batch,
            "packet": str(packet_path.relative_to(ROOT)),
            "expected_rows": len(expected),
            "expected_unique_prs": len(set(expected)),
            "payload_duplicate_ids": sorted(
                number for number, count in duplicates.items() if count > 1
            ),
            "receipt_refs": source["receipt_refs"],
            "source_table_parser_rows_extracted": source[
                "receipt_comment_rows_extracted"
            ],
            "source_table_parser_unmatched_snapshot_ids": source[
                "source_table_parser_unmatched_snapshot_ids"
            ],
            "source_table_parser_extra_ids": source["source_table_parser_extra_ids"],
            "live_label_ledger_rows": len(rows),
            "live_label_missing_ids": sorted(
                row["pr"] for row in rows if not row["audit_labels"]
            ),
            "live_label_multi_outcome_ids": sorted(
                row["pr"] for row in rows if len(row["audit_labels"]) > 1
            ),
            "current_live_label_rows": len(rows),
            "current_label_status_counts": dict(sorted(status.items())),
            "rows": rows,
        }
    )

fleet_ledger = json.loads(
    (
        ROOT
        / "doc/2026-11-24T00-47-16Z_audit_merged-pr-audit-lane4/supplements/ledger-fleet.json"
    ).read_text()
)
fleet_rows = []
for ledger_row in fleet_ledger:
    number = int(ledger_row["number"])
    item = by_repo["dezren39/fleet"].get(number)
    labels = [label["name"] for label in (item or {}).get("labels", [])]
    outcomes = sorted(label for label in labels if label.startswith("audit:"))
    fleet_rows.append(
        {
            "pr": number,
            "ledger_verdict": ledger_row.get("label"),
            "audit_labels": outcomes,
            "exactly_one_live_outcome": len(outcomes) == 1,
            "live_matches_ledger": outcomes == [ledger_row.get("label")],
        }
    )

result = {
    "snapshot_at": SUMMARY["snapshot_at"],
    "checked_through": SUMMARY["checked_at"],
    "main_sha": SUMMARY["main_sha"],
    "batch_count": len(batches),
    "batches": batches,
    "fleet_report": {
        "rows": len(fleet_rows),
        "unique_prs": len({row["pr"] for row in fleet_rows}),
        "exactly_one_live_outcome": sum(
            row["exactly_one_live_outcome"] for row in fleet_rows
        ),
        "live_label_mismatches": [
            row for row in fleet_rows if not row["live_matches_ledger"]
        ],
        "rows_detail": fleet_rows,
    },
    "frontier_counts": {
        repo: {
            "frozen_window_unbatched": len(row["frozen_window_unbatched_ids"]),
            "post_snapshot_unbatched": len(row["post_snapshot_unbatched_ids"]),
            "total_unbatched": row["frontier_count"],
        }
        for repo, row in SUMMARY["repos"].items()
    },
    "source_exceptions": {
        "summary_only_or_non-table_receipts": [
            f"{row['repo']}:{row['batch']}"
            for row in BATCH_INDEX["batches"]
            if row["receipt_type"] != "table-material-extracted"
        ],
        "search_index_omission_pr_11276": "Direct PR readback at supplements/source/pr-11276.json confirms merged and audit:complete; not present in search pages.",
        "label_repair_pr_11991": "Issue-comment receipt 7212768885 records audit:complete; live PR API had no audit label; the recorded label was applied and re-read at 2026-12-12T00:09Z.",
        "multi_outcome_labels": "The report preserves all current audit:* labels rather than deleting additive audit:bug-filed/audit:gap-filed labels; each exception remains linked to the cited batch receipt and source comment.",
    },
}
path = SUPPLEMENTS / "frozen-live-outcomes.json"
path.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
print(
    json.dumps(
        {
            "batch_count": result["batch_count"],
            "fleet_rows": result["fleet_report"]["rows"],
            "frontier_counts": result["frontier_counts"],
            "source_summary_only": result["source_exceptions"][
                "summary_only_or_non-table_receipts"
            ],
            "batch_label_anomalies": [
                {
                    "batch": f"{batch['repo']}:{batch['batch']}",
                    "counts": batch["current_label_status_counts"],
                }
                for batch in batches
                if any(
                    key != "exactly-one" for key in batch["current_label_status_counts"]
                )
            ],
            "fleet_label_mismatches": len(
                result["fleet_report"]["live_label_mismatches"]
            ),
            "path": str(path.relative_to(ROOT)),
        },
        indent=2,
    )
)
