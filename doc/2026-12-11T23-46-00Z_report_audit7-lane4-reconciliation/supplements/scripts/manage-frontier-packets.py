#!/usr/bin/env python3
"""Validate or enqueue the exact AUDIT-7 frontier packets.

Command line contract: exactly one of --validate-only or --enqueue. argparse
rejects all other arguments before filesystem access, subprocesses, or writes.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
mode = parser.add_mutually_exclusive_group(required=True)
mode.add_argument("--validate-only", action="store_true")
mode.add_argument("--enqueue", action="store_true")
args = parser.parse_args()

ROOT = Path(__file__).resolve().parents[4]
SUPPLEMENTS = Path(__file__).resolve().parents[1]
PACKET_DIR = SUPPLEMENTS / "new-frontier-packets"
manifest_path = PACKET_DIR / "manifest.json"
if not manifest_path.exists():
    raise SystemExit("frontier packet manifest is missing")
manifest = json.loads(manifest_path.read_text())
packets = manifest["batches"]
if len(packets) != manifest["packet_count"]:
    raise SystemExit("packet count differs from manifest")
if len({row["dedupe_key"] for row in packets}) != len(packets):
    raise SystemExit("duplicate dedupe key in manifest")

validated = []
for row in packets:
    path = ROOT / row["packet"]
    packet = json.loads(path.read_text())
    numbers = packet["payload"]["slice"]["pr_numbers"]
    if len(numbers) != row["count"] or len(numbers) != len(set(numbers)):
        raise SystemExit(f"packet count/uniqueness mismatch: {path}")
    if packet["dedupe_key"] != row["dedupe_key"]:
        raise SystemExit(f"dedupe key mismatch: {path}")
    result = subprocess.run(
        ["fleet", "queue", "validate", str(path)],
        check=True,
        text=True,
        capture_output=True,
    )
    validated.append(
        {"packet": row["packet"], "stdout": result.stdout, "stderr": result.stderr}
    )

validation_path = SUPPLEMENTS / "packet-validation.json"
validation_path.write_text(
    json.dumps(
        {"manifest": str(manifest_path.relative_to(ROOT)), "results": validated},
        indent=2,
        sort_keys=True,
    )
    + "\n"
)
print(f"validated {len(validated)} packets / {manifest['total_pr_ids']} PR IDs")

if args.enqueue:
    outcomes = []
    output_path = SUPPLEMENTS / "enqueued-tasks.json"
    for row in packets:
        path = ROOT / row["packet"]
        result = subprocess.run(
            [
                "fleet",
                "queue",
                "enqueue",
                str(path),
                "--queue",
                "repo-health-code-pilot",
            ],
            check=True,
            text=True,
            capture_output=True,
        )
        entry = {
            "packet": row["packet"],
            "repo": row["repo"],
            "slice": row["number"],
            "pr_count": row["count"],
            "stdout": result.stdout.strip(),
            "stderr": result.stderr.strip(),
        }
        outcomes.append(entry)
        output_path.write_text(
            json.dumps(
                {"manifest": manifest, "enqueues": outcomes}, indent=2, sort_keys=True
            )
            + "\n"
        )
    print(
        f"enqueued {len(outcomes)} exact frontier slices; receipt: {output_path.relative_to(ROOT)}"
    )
