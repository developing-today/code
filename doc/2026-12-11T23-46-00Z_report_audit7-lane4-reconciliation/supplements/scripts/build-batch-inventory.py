#!/usr/bin/env python3
"""Build a machine-readable inventory of AUDIT-7's 24 frozen batch inputs.

Command line contract: no arguments; reject arguments before filesystem access.
"""

from __future__ import annotations

import json
import re
import sys
from collections import Counter
from pathlib import Path

if len(sys.argv) != 1:
    raise SystemExit("usage: build-batch-inventory.py")

ROOT = Path(__file__).resolve().parents[4]
SUPPLEMENTS = Path(__file__).resolve().parents[1]
PACKETS = (
    ROOT / "doc/2026-11-24T00-47-16Z_audit_merged-pr-audit-lane4/supplements/packets"
)
COMMENTS = SUPPLEMENTS / "source/issue-13879"
RECEIPTS = {
    "developing-today/code:1": [7140608928],
    "developing-today/code:2": [7123871121, 7123075682],
    "developing-today/code:3": [7207924095, 18646],
    "developing-today/code:4": [7123928862],
    "developing-today/code:5": [7119133064],
    "developing-today/code:6": [7119299792],
    "developing-today/code:7": [7118974265],
    "developing-today/code:8": [7120138374],
    "developing-today/code:9": [7126172710],
    "developing-today/code:10": [
        7226014878,
        7226103658,
        7226233255,
        7226293771,
        7226374051,
        7226439917,
        7226492928,
        7226585361,
        7226683346,
        7226779573,
        7226832101,
        7226906249,
        7226993489,
        7227082394,
        7227184703,
        7227258257,
        7227362289,
    ],
    "developing-today/code:11": [7119644046],
    "developing-today/code:12": [7218239219],
    "developing-today/code:13": [7120002933],
    "developing-today/code:14": [7119812964],
    "developing-today-forks/opencode:1": [7121197617],
    "developing-today-forks/opencode:2": [7120859427],
    "developing-today-forks/opencode:3": [
        7566617999,
        7451141931,
        7451681459,
        7451332276,
        7451260178,
    ],
    "developing-today-forks/opencode:4": [7123354853],
    "developing-today-forks/opencode:5": [7123397887],
    "developing-today-forks/openchamber:1": [7123525361, 7124342870],
    "developing-today-forks/openchamber:2": [7123272708],
    "developing-today-forks/openchamber:3": [7124321902],
    "developing-today-forks/openchamber:4": [7122751504],
    "developing-today-forks/openchamber:5": [7120110148],
}

comments = {}
for path in COMMENTS.glob("comments-p*.json"):
    for comment in json.loads(path.read_text()):
        comments[int(comment["id"])] = comment["body"]

row_rx = re.compile(r"^\|\s*([^|]+)\|")


def source_row_ids(body: str) -> list[int]:
    rows = []
    for line in body.splitlines():
        if match := row_rx.match(line):
            cell = match.group(1).strip()
            number = re.search(r"(?:^|\D)(\d+)(?:\D|$)", cell)
            if number:
                rows.append(int(number.group(1)))
        for match in re.finditer(r"(?:^|[|\s-])(\d+)\s*->", line):
            rows.append(int(match.group(1)))
    # Several receipts ledger by outcome as comma-separated PR lists.
    in_outcome_section = False
    for line in body.splitlines():
        if re.match(
            r"^#{1,4}\s+audit:(?:complete|partial|completed-later|no-issue|gap-filed|bug-filed)",
            line,
        ):
            in_outcome_section = True
            tail = line.split(":", 1)[-1]
            if ")" in tail:
                tail = tail.split(")", 1)[-1]
        elif re.match(r"^#{1,4}\s+", line):
            in_outcome_section = False
            continue
        elif re.match(
            r"^\s*-\s+(?:complete|partial|completed-later|no-issue|gap-filed|bug-filed)(?:\s+\(\d+\))?:",
            line,
            re.I,
        ):
            in_outcome_section = True
            tail = line.split(":", 1)[1]
        elif in_outcome_section:
            tail = line
        else:
            continue
        for token in tail.split(","):
            match = re.match(r"\s*#?(\d+)\b", token)
            if match:
                rows.append(int(match.group(1)))
    return rows


batches = []
for packet in sorted(PACKETS.glob("*-b[0-9]*.json")):
    data = json.loads(packet.read_text())
    slice_data = data["payload"]["slice"]
    repo = slice_data["repo"]
    batch = int(slice_data["batch"])
    key = f"{repo}:{batch}"
    expected = [int(number) for number in slice_data["pr_numbers"]]
    expected_counts = Counter(expected)
    reference_ids = list(RECEIPTS[key])
    if key == "developing-today/code:10":
        reference_ids.extend(
            comment_id
            for comment_id, body in comments.items()
            if "task 21583" in body or re.search(r"batch 10/14", body, re.I)
        )
    elif key == "developing-today/code:12":
        reference_ids.extend(
            comment_id
            for comment_id, body in comments.items()
            if "task 21585" in body or re.search(r"batch 12/14", body, re.I)
        )
    elif repo == "developing-today-forks/opencode":
        task_id = 21605 + batch
        reference_ids.extend(
            comment_id
            for comment_id, body in comments.items()
            if f"task {task_id}" in body
            and re.search(r"ledger|receipt|batch", body, re.I)
        )
    elif repo == "developing-today-forks/openchamber":
        task_id = 21600 + batch
        reference_ids.extend(
            comment_id
            for comment_id, body in comments.items()
            if f"task {task_id}" in body
            and re.search(r"ledger|receipt|batch", body, re.I)
        )
    reference_ids = sorted(set(reference_ids))
    source_bodies = [comments[ref] for ref in reference_ids if ref in comments]
    # #18646 is the merged code batch-3 closeout PR, not a GitHub comment.
    table_ids = [number for body in source_bodies for number in source_row_ids(body)]
    counts = Counter(table_ids)
    batches.append(
        {
            "repo": repo,
            "batch": batch,
            "packet": str(packet.relative_to(ROOT)),
            "expected_rows": len(expected),
            "expected_unique_prs": len(expected_counts),
            "expected_payload_duplicates": sorted(
                number for number, count in expected_counts.items() if count > 1
            ),
            "expected_min": min(expected) if expected else None,
            "expected_max": max(expected) if expected else None,
            "receipt_refs": reference_ids,
            "receipt_comment_rows_extracted": len(table_ids),
            "receipt_unique_rows_extracted": len(counts),
            "receipt_duplicate_rows_extracted": sorted(
                number for number, count in counts.items() if count > 1
            ),
            "source_table_parser_extra_ids": sorted(set(counts) - set(expected_counts)),
            "source_table_parser_unmatched_snapshot_ids": sorted(
                set(expected_counts) - set(counts)
            ),
            "source_table_parser_complete_set": set(counts) == set(expected_counts),
            "receipt_type": "table-material-extracted"
            if table_ids
            else "summary-only-or-non-table; inspect cited receipt",
        }
    )

result = {
    "packet_count": len(batches),
    "batch_count_by_repo": dict(Counter(batch["repo"] for batch in batches)),
    "batches": batches,
    "fleet_report": {
        "source": "doc/2026-11-24T00-47-16Z_audit_merged-pr-audit-lane4/supplements/ledger-fleet.json",
        "rows": 92,
        "receipt_refs": [
            "doc/2026-11-24T00-47-16Z_audit_merged-pr-audit-lane4/supplements/progress-fleet-slice.md",
            "code#13879 comment 7118375669",
        ],
    },
    "code_batch3": {
        "source": "doc/20261202_merged-pr-audit_audit7-batch3-closeout/supplements/ledger-b3.json",
        "entries": 250,
        "receipt_ref": "code#13879 comment 7361813544",
    },
}
(SUPPLEMENTS / "frozen-batch-inventory.json").write_text(
    json.dumps(result, indent=2, sort_keys=True) + "\n"
)
print(
    json.dumps(
        {
            "packet_count": len(batches),
            "batch_count_by_repo": result["batch_count_by_repo"],
            "row_table_extracted": sum(
                bool(batch["receipt_comment_rows_extracted"]) for batch in batches
            ),
            "summary_only": [
                f"{batch['repo']}:{batch['batch']}"
                for batch in batches
                if not batch["receipt_comment_rows_extracted"]
            ],
            "source_table_parser_incomplete": [
                {
                    "batch": f"{batch['repo']}:{batch['batch']}",
                    "unmatched": len(
                        batch["source_table_parser_unmatched_snapshot_ids"]
                    ),
                    "extra": len(batch["source_table_parser_extra_ids"]),
                }
                for batch in batches
                if not batch["source_table_parser_complete_set"]
            ],
        },
        indent=2,
    )
)
