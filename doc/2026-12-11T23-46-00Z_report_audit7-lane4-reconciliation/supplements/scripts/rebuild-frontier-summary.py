#!/usr/bin/env python3
"""Rebuild the merged-PR frontier from preserved fleet-gh search pages.

Command line contract: no arguments; reject arguments before filesystem access.
"""

from __future__ import annotations

import datetime as dt
import json
import sys
from collections import Counter
from pathlib import Path

if len(sys.argv) != 1:
    raise SystemExit("usage: rebuild-frontier-summary.py")

ROOT = Path(__file__).resolve().parents[4]
SUPPLEMENTS = Path(__file__).resolve().parents[1]
RAW = SUPPLEMENTS / "github-search"
SUMMARY = SUPPLEMENTS / "frontier-summary.json"
SNAPSHOT_AT = dt.datetime.fromisoformat("2026-11-24T00:39:00+00:00")
REPOS = {
    "developing-today/code": "code",
    "developing-today-forks/opencode": "opencode",
    "developing-today-forks/openchamber": "openchamber",
    "dezren39/fleet": "fleet",
}

if not SUMMARY.exists():
    raise SystemExit(
        "missing fetch-reconcile.py readback summary; do not guess the checked-through timestamp"
    )
prior = json.loads(SUMMARY.read_text())
checked_at = dt.datetime.fromisoformat(prior["checked_at"].replace("Z", "+00:00"))
main_sha = prior["main_sha"]

snapshots = {}
for repo, name in REPOS.items():
    if name == "fleet":
        ledger = json.loads(
            (
                ROOT
                / "doc/2026-11-24T00-47-16Z_audit_merged-pr-audit-lane4/supplements/ledger-fleet.json"
            ).read_text()
        )
        snapshots[repo] = {int(row["number"]) for row in ledger}
    else:
        packet_dir = (
            ROOT
            / "doc/2026-11-24T00-47-16Z_audit_merged-pr-audit-lane4/supplements/packets"
        )
        snapshots[repo] = set()
        for packet in packet_dir.glob(f"{repo.replace('/', '-')}-b[0-9]*.json"):
            task = json.loads(packet.read_text())
            snapshots[repo].update(
                int(number) for number in task["payload"]["slice"]["pr_numbers"]
            )

summary = {
    "snapshot_at": SNAPSHOT_AT.isoformat().replace("+00:00", "Z"),
    "checked_at": prior["checked_at"],
    "main_sha": main_sha,
    "search_readbacks": {},
    "repos": {},
}
for repo, slug in REPOS.items():
    entries = {}
    for path in (RAW / repo.replace("/", "__")).glob("*.json"):
        if "-readbacks" in path.name:
            readback = json.loads(path.read_text())
            summary["search_readbacks"][str(path.relative_to(SUPPLEMENTS))] = readback
            continue
        data = json.loads(path.read_text())
        for item in data.get("items", []):
            number = int(item["number"])
            entries[number] = item
    if repo == "developing-today/code":
        for filename in ("pr-11276.json", "pr-11991-after.json"):
            direct_path = SUPPLEMENTS / "source" / filename
            if direct_path.exists():
                direct = json.loads(direct_path.read_text())
                entries[int(direct["number"])] = direct
    dated = {
        number: item
        for number, item in entries.items()
        if item.get("closed_at")
        and dt.datetime.fromisoformat(item["closed_at"].replace("Z", "+00:00"))
        <= checked_at
    }
    frozen_window = {
        number
        for number, item in dated.items()
        if dt.datetime.fromisoformat(item["closed_at"].replace("Z", "+00:00"))
        <= SNAPSHOT_AT
    }
    frozen_window_unbatched = sorted(frozen_window - snapshots[repo])
    post_snapshot_unbatched = sorted(
        number
        for number, item in dated.items()
        if dt.datetime.fromisoformat(item["closed_at"].replace("Z", "+00:00"))
        > SNAPSHOT_AT
        and number not in snapshots[repo]
    )
    frontier_ids = sorted(set(frozen_window_unbatched) | set(post_snapshot_unbatched))
    live_outcomes = Counter()
    missing_labels = []
    for number in snapshots[repo]:
        item = dated.get(number)
        labels = [label["name"] for label in (item or {}).get("labels", [])]
        outcomes = sorted(label for label in labels if label.startswith("audit:"))
        if len(outcomes) == 1:
            live_outcomes[outcomes[0]] += 1
        else:
            missing_labels.append(
                {"number": number, "outcomes": outcomes, "found": item is not None}
            )
    summary["repos"][repo] = {
        "frozen_unique_ids": len(snapshots[repo]),
        "merged_by_snapshot_search": len(frozen_window),
        "snapshot_ids_missing_from_search": sorted(snapshots[repo] - set(dated)),
        "frozen_window_unbatched_ids": frozen_window_unbatched,
        "post_snapshot_unbatched_ids": post_snapshot_unbatched,
        "frontier_ids": frontier_ids,
        "frontier_count": len(frontier_ids),
        "frozen_live_outcome_label_counts": dict(sorted(live_outcomes.items())),
        "frozen_prs_without_exactly_one_live_outcome_label": sorted(
            missing_labels, key=lambda row: row["number"]
        ),
    }

SUMMARY.write_text(json.dumps(summary, indent=2, sort_keys=True) + "\n")
print(
    json.dumps(
        {
            "snapshot_at": summary["snapshot_at"],
            "checked_at": summary["checked_at"],
            "main_sha": summary["main_sha"],
            "readback_buckets": len(summary["search_readbacks"]),
            "unstable_buckets": [
                path
                for path, result in summary["search_readbacks"].items()
                if not result.get("stable")
            ],
            "repos": {
                repo: {
                    "frozen_unique": data["frozen_unique_ids"],
                    "merged_by_snapshot": data["merged_by_snapshot_search"],
                    "frozen_window_unbatched": len(data["frozen_window_unbatched_ids"]),
                    "post_snapshot_unbatched": len(data["post_snapshot_unbatched_ids"]),
                    "frontier_count": data["frontier_count"],
                    "frontier_first": data["frontier_ids"][:5],
                    "frontier_last": data["frontier_ids"][-5:],
                    "without_exactly_one_live_outcome": len(
                        data["frozen_prs_without_exactly_one_live_outcome_label"]
                    ),
                }
                for repo, data in summary["repos"].items()
            },
        },
        indent=2,
    )
)
