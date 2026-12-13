#!/usr/bin/env python3
"""Generate exact ≤250-PR AUDIT-7 feature_slice packets from frontier-summary.json.

Command line contract: no arguments; reject arguments before reading or writing.
This script creates packet files only; enqueueing is a separate explicit step.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

if len(sys.argv) != 1:
    raise SystemExit("usage: make-frontier-packets.py")

ROOT = Path(__file__).resolve().parents[4]
SUPPLEMENTS = Path(__file__).resolve().parents[1]
summary_path = SUPPLEMENTS / "frontier-summary.json"
if not summary_path.exists():
    raise SystemExit(
        "frontier-summary.json is missing; fetch and stabilize the census first"
    )
summary = json.loads(summary_path.read_text())

TEMPLATE_DIR = (
    ROOT / "doc/2026-11-24T00-47-16Z_audit_merged-pr-audit-lane4/supplements/packets"
)
TEMPLATES = {
    "developing-today/code": TEMPLATE_DIR / "developing-today-code-b14.json",
    "developing-today-forks/opencode": TEMPLATE_DIR
    / "developing-today-forks-opencode-b5.json",
    "developing-today-forks/openchamber": TEMPLATE_DIR
    / "developing-today-forks-openchamber-b5.json",
    "dezren39/fleet": TEMPLATE_DIR / "developing-today-forks-openchamber-b5.json",
}
START_BATCH = {
    "developing-today/code": 15,
    "developing-today-forks/opencode": 6,
    "developing-today-forks/openchamber": 6,
    "dezren39/fleet": 2,
}
QUEUE_REPO = {"dezren39/fleet": "developing-today/code"}
OUT = SUPPLEMENTS / "new-frontier-packets"
now = summary["checked_at"]

spec = (
    "AUDIT-7 Lane 4 (MERGED-PR-AUDIT) follow-on. Audit each PR number in this "
    "packet one by one: read the full PR body and file patch, identify the "
    "spawning issue (especially Closes/Fixes), read the issue and comments, "
    "check later merged PRs before filing, apply exactly one Lane 4 outcome "
    "label, and post a per-PR ledger on code#13879. Use fleet gh for reads and "
    "the documented GitHub App write path; do not reopen issues (Lane 2 owns "
    "closure corrections). Do not redo earlier batch audits."
)

batches = []
for repo, repo_data in summary["repos"].items():
    ids = [int(n) for n in repo_data["frontier_ids"]]
    if len(ids) != len(set(ids)):
        raise SystemExit(f"frontier contains duplicate IDs for {repo}")
    chunks = [ids[i : i + 250] for i in range(0, len(ids), 250)]
    if not chunks:
        continue
    template_path = TEMPLATES[repo]
    template = json.loads(template_path.read_text())
    for offset, numbers in enumerate(chunks):
        number = START_BATCH[repo] + offset
        queue_repo = QUEUE_REPO.get(repo, repo)
        dedupe_number = number if queue_repo == repo else 47 + offset
        packet = json.loads(json.dumps(template))
        slice_data = packet["payload"]["slice"]
        packet["title"] = (
            f"AUDIT-7 Lane 4 merged-PR frontier: {repo} slice {number} ({len(numbers)} PRs)"
        )
        packet["body"] = (
            f"{spec}\n\nRepository: {repo}\nTracking issue: "
            "https://github.com/developing-today/code/issues/13879\n"
            f"Checked through: {now}\n"
            f"Exact PR numbers are in payload.slice.pr_numbers ({len(numbers)} IDs)."
        )
        packet["dedupe_key"] = (
            f"repo-health:v1:slice:{queue_repo}:issue:13879:slice-{dedupe_number}"
        )
        packet["payload"]["repo"] = queue_repo
        packet["payload"]["issue"] = {
            "number": 13879,
            "title": "AUDIT-7 Lane 4 merged-PR audit",
            "url": "https://github.com/developing-today/code/issues/13879",
        }
        packet["payload"]["problem"] = (
            f"{len(numbers)} merged PRs in {repo} were absent from the frozen "
            f"2026-11-24 census or merged after it, through {now}. Audit exactly "
            "these PRs; do not repeat the original frozen batches."
        )
        slice_data["lane"] = "AUDIT-7 Lane 4"
        slice_data["repo"] = repo
        slice_data["batch"] = number
        slice_data["batches"] = START_BATCH[repo] + len(chunks) - 1
        slice_data["pr_numbers"] = numbers
        slice_data["parent_issue"] = 13879
        slice_data["number"] = dedupe_number
        slice_data["criterion"] = (
            f"Every PR number in this exact {repo} slice has one source-backed "
            "PR-vs-spawning-issue verdict and exactly one current audit:* label."
        )
        slice_data["done_check"] = (
            "Read back the batch ledger comment on code#13879 and verify every "
            "number in payload.slice.pr_numbers occurs exactly once with a "
            "verdict, label, and any follow-up links."
        )
        slice_data["owned_paths"] = ["audit-7/lane-4"]
        packet["payload"]["scope"] = {
            "include": [spec],
            "exclude": [
                "Reopening or correcting closed issues (Lane 2 owns that)",
                "Auditing PRs outside payload.slice.pr_numbers",
                "Repeating an earlier frozen batch audit",
            ],
        }
        packet["payload"]["acceptance"] = [
            f"Ledger comment on code#13879 covers all {len(numbers)} exact PR IDs in payload.slice.pr_numbers with verdicts, outcome labels, and linked follow-ups."
        ]
        packet["payload"]["priority_reason"] = (
            "Completes exhaustive AUDIT-7 Lane 4 scope without duplicating the "
            "frozen batches; the exact IDs were found by a repeat-read merged-PR census."
        )
        packet["payload"]["evidence"] = [
            f"Frozen batch snapshot at 2026-11-24T00:39:00Z does not cover these IDs; source: {summary_path.relative_to(ROOT)}.",
            f"Current merged-PR census checked through {now}; main SHA {summary['main_sha']}.",
            "The parent tracker is developing-today/code#13879; both it and umbrella #13871 were read live before dispatch.",
        ]
        packet["payload"]["tests"] = [
            "Oracle: the tracker ledger PR-number set equals this packet's unique pr_numbers set; missing, extra, and duplicate IDs are empty.",
            "Oracle: every row has exactly one audit:* label and its label equals the ledger verdict.",
        ]
        packet["payload"]["dedupe"] = {
            "checked_at": now,
            "basis": f"Exact set subtraction against all frozen Lane 4 packet IDs, using the live merged-PR census at main {summary['main_sha']}; prior queued task census checked with task 28188.",
        }
        packet["payload"]["timebox_minutes"] = 45
        OUT.mkdir(parents=True, exist_ok=True)
        path = OUT / f"{repo.replace('/', '-')}-slice-{number}.json"
        path.write_text(json.dumps(packet, indent=2, sort_keys=True) + "\n")
        batches.append(
            {
                "repo": repo,
                "number": number,
                "count": len(numbers),
                "packet": str(path.relative_to(ROOT)),
                "dedupe_key": packet["dedupe_key"],
            }
        )

manifest = {
    "checked_at": now,
    "main_sha": summary["main_sha"],
    "packet_count": len(batches),
    "total_pr_ids": sum(batch["count"] for batch in batches),
    "batches": batches,
}
(OUT / "manifest.json").write_text(
    json.dumps(manifest, indent=2, sort_keys=True) + "\n"
)
print(
    json.dumps(
        {
            "packet_count": len(batches),
            "total_pr_ids": manifest["total_pr_ids"],
            "batches": batches,
        },
        indent=2,
    )
)
