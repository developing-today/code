#!/usr/bin/env python3
"""Oracle: hand-built duplicate/near-duplicate/distinct chunk triples and
the keep-all rule -- merge is a link decision, never a delete; reruns
against the ledger record zero new decisions."""

import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SCRIPT = HERE.parent / "dedup_batch.py"
spec = importlib.util.spec_from_file_location("dedup_batch", SCRIPT)
dedup = importlib.util.module_from_spec(spec)
spec.loader.exec_module(dedup)

BASE = " ".join(f"word{i}" for i in range(60))


def rec(id_, text, hash_=None, sensitivity="personal"):
    return {
        "id": id_,
        "text": text,
        "content_hash": hash_ or f"h{id_}",
        "sensitivity": sensitivity,
        "store": "test",
    }


class DecideTest(unittest.TestCase):
    def test_exact_hash_merges_as_link(self):
        decisions, counts = dedup.decide([rec(2, BASE, "same"), rec(1, BASE, "same")])
        self.assertEqual(counts["merge_link"], 1)
        self.assertEqual(decisions[0]["canonical_id"], 1)
        self.assertEqual(decisions[0]["duplicate_id"], 2)
        self.assertEqual(decisions[0]["reason"], "exact_content_hash")

    def test_normalized_identical_merges(self):
        decisions, _ = dedup.decide([rec(1, BASE), rec(2, BASE.upper() + "  !!!")])
        self.assertEqual(decisions[0]["decision"], "merge_link")
        self.assertEqual(decisions[0]["reason"], "normalized_identical")

    def test_near_duplicate_queues_not_merges(self):
        near = BASE.rsplit(" ", 3)[0] + " changed tail words"
        decisions, counts = dedup.decide([rec(1, BASE), rec(2, near)])
        self.assertEqual(counts["queue_review"], 1)
        self.assertEqual(counts["merge_link"], 0)
        self.assertGreaterEqual(decisions[0]["jaccard"], 0.85)

    def test_distinct_not_recorded(self):
        other = " ".join(f"other{i}" for i in range(60))
        decisions, counts = dedup.decide([rec(1, BASE), rec(2, other)])
        self.assertEqual(decisions, [])
        self.assertEqual(counts["distinct_pairs"], 0)  # never even blocked together

    def test_short_texts(self):
        decisions, _ = dedup.decide([rec(1, "hello world"), rec(2, "Hello, world!")])
        self.assertEqual(decisions[0]["decision"], "merge_link")


class CliTest(unittest.TestCase):
    def test_ledger_idempotent_and_secret_skipped(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            inp = root / "in.jsonl"
            rows = [
                rec(1, BASE),
                rec(2, BASE.upper()),
                rec(3, BASE, sensitivity="local-only"),
            ]
            inp.write_text("".join(json.dumps(r) + "\n" for r in rows))
            out, ledger = root / "out.jsonl", root / "ledger.jsonl"
            cmd = [
                sys.executable,
                str(SCRIPT),
                "--input",
                str(inp),
                "--output",
                str(out),
                "--ledger",
                str(ledger),
            ]
            first = json.loads(
                subprocess.run(cmd, capture_output=True, text=True, check=True).stdout
            )
            second = json.loads(
                subprocess.run(cmd, capture_output=True, text=True, check=True).stdout
            )
            self.assertEqual(first["new_decisions"], 1)
            self.assertEqual(first["skipped_secret_tier"], 1)
            self.assertEqual(second["new_decisions"], 0)
            self.assertEqual(second["already_recorded"], 1)
            self.assertEqual(len(ledger.read_text().splitlines()), 1)


if __name__ == "__main__":
    unittest.main()
