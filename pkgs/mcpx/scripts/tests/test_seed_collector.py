#!/usr/bin/env python3
"""Focused seed-collector regressions for pagination and branch carry-forward.

Run: python3 -I pkgs/mcpx/scripts/tests/test_seed_collector.py
"""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))

from seed_collector import flatten_run_pages, merge_seed_records  # noqa: E402


class SeedCollectorTest(unittest.TestCase):
    def test_flatten_pages_keeps_old_eligible_failure_after_200_runs(self):
        # The API returns newest first. The oldest failing run is the
        # 201st result, beyond the old fixed --limit 200 query.
        runs = [
            {
                "databaseId": index,
                "conclusion": "failure" if index == 1 else "success",
                "createdAt": f"2026-11-{(index % 28) + 1:02d}T00:00:00Z",
            }
            for index in range(201, 0, -1)
        ]
        pages = [
            {"workflow_runs": runs[:100]},
            {"workflow_runs": runs[100:200]},
            {"workflow_runs": runs[200:]},
        ]

        collected = flatten_run_pages(pages)

        # Oracle: API pagination includes every page in the artifact
        # retention window, including the oldest failing run after the
        # first 200 recent completions.
        self.assertEqual(len(collected), 201)
        self.assertEqual(collected[0]["databaseId"], 201)
        self.assertEqual(collected[-1]["databaseId"], 1)
        self.assertEqual(collected[-1]["conclusion"], "failure")

    def test_merge_preserves_prior_branch_records_and_adds_new_batch(self):
        with tempfile.TemporaryDirectory(prefix="mcpx-seed-collector-") as tmp:
            root = Path(tmp)
            previous = root / "previous" / "v1"
            current = root / "main" / "v1"
            new = root / "new" / "v1"
            destination = root / "destination" / "v1"
            old_record = previous / "2026" / "10" / "older.json"
            main_record = current / "2026" / "11" / "main.json"
            new_record = new / "2026" / "12" / "new.json"
            old_record.parent.mkdir(parents=True)
            main_record.parent.mkdir(parents=True)
            new_record.parent.mkdir(parents=True)
            old_record.write_text('{"seed":"older"}\n', encoding="utf-8")
            main_record.write_text('{"seed":"main"}\n', encoding="utf-8")
            new_record.write_text('{"seed":"new"}\n', encoding="utf-8")

            # The existing bot branch is overlaid onto the fresh-main
            # checkout, then the current batch is added without deleting
            # either prior or main records.
            merge_seed_records(previous, current, new, destination)

            self.assertEqual(
                (destination / "2026" / "10" / "older.json").read_text(encoding="utf-8"),
                '{"seed":"older"}\n',
            )
            self.assertEqual(
                (destination / "2026" / "11" / "main.json").read_text(encoding="utf-8"),
                '{"seed":"main"}\n',
            )
            self.assertEqual(
                (destination / "2026" / "12" / "new.json").read_text(encoding="utf-8"),
                '{"seed":"new"}\n',
            )


if __name__ == "__main__":
    unittest.main()
