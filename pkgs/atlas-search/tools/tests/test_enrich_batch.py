#!/usr/bin/env python3
"""Oracles for enrich_batch (#37138): caps refuse before billing,
secret tier never leaves, stamps make reruns idempotent."""

import argparse
import json
import sys
import tempfile
import unittest
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import enrich_batch as eb


class EnrichBatchTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def args(self, records, **kw):
        inp = self.dir / "in.jsonl"
        inp.write_text("\n".join(json.dumps(r) for r in records) + "\n")
        base = dict(
            input=str(inp), output=str(self.dir / "out.jsonl"),
            ledger=str(self.dir / "ledger.json"), model=eb.DEFAULT_MODEL,
            batch_size=50, monthly_cap=100.0, run_cap=5.0, execute=False,
        )
        base.update(kw)
        return argparse.Namespace(**base)

    def test_secret_tier_never_eligible(self):
        todo, skipped = eb.eligible(
            [{"id": "1", "text": "x", "sensitivity": "sensitive"},
             {"id": "2", "text": "y", "sensitivity": "public"}], eb.DEFAULT_MODEL)
        self.assertEqual([r["id"] for r in todo], ["2"])
        self.assertEqual(skipped["secret_tier"], 1)

    def test_already_enriched_skipped_idempotent(self):
        rec = {"id": "1", "text": "x", "sensitivity": "public",
               "enrichment": {"model": eb.DEFAULT_MODEL,
                              "prompt_version": eb.PROMPT_VERSION}}
        todo, skipped = eb.eligible([rec], eb.DEFAULT_MODEL)
        self.assertEqual(todo, [])
        self.assertEqual(skipped["already_enriched"], 1)

    def test_run_cap_refuses_before_execute(self):
        recs = [{"id": str(i), "text": "z" * 4000, "sensitivity": "public"}
                for i in range(50)]
        report = eb.run(self.args(recs, run_cap=0.0001, execute=True))
        self.assertFalse(report["executed"])
        self.assertIn("per-run cap", report["refused"])

    def test_monthly_cap_refuses_no_topups(self):
        ledger = eb.Ledger.load(self.dir / "ledger.json")
        ledger.record(datetime.now(timezone.utc).strftime("%Y-%m"), 99.99999, 1)
        recs = [{"id": "1", "text": "hello world " * 100, "sensitivity": "public"}]
        report = eb.run(self.args(recs, execute=True))
        self.assertFalse(report["executed"])
        self.assertIn("monthly cap", report["refused"])

    def test_dry_run_default(self):
        recs = [{"id": "1", "text": "hello", "sensitivity": "public"}]
        report = eb.run(self.args(recs))
        self.assertFalse(report["executed"])
        self.assertIn("dry-run", report["refused"])
        self.assertEqual(report["batch"], 1)
        self.assertGreater(report["estimate_usd"], 0)


if __name__ == "__main__":
    unittest.main()
