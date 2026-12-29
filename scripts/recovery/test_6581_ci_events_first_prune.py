#!/usr/bin/env python3
"""Offline evidence-boundary check for the #6581 first prune receipt."""

from pathlib import Path
import re
import unittest


ROOT = Path(__file__).resolve().parents[2]
RECEIPT = ROOT / "doc/2026-12-11_6581_ci-events-first-prune.md"


class FirstPruneReceiptBoundaryTest(unittest.TestCase):
    def test_receipt_keeps_runtime_unknown_and_query_read_only(self):
        """The oracle is receipt text: unknown runtime, SELECT only, no manual prune claim."""
        receipt = RECEIPT.read_text()
        self.assertIn("execution result is **unverified**", receipt)
        self.assertIn("not evidence that the invocation ran or failed", receipt)
        self.assertIn("No prune was invoked manually", receipt)
        self.assertIn("SELECT count(*)", receipt)
        self.assertNotRegex(
            receipt, re.compile(r"(?im)^\s*(DELETE|UPDATE|INSERT|REPLACE)\s+")
        )
        self.assertIn("criterion remains open", receipt)
        self.assertIn("82,583", receipt)
        self.assertIn("0 |", receipt)


if __name__ == "__main__":
    unittest.main()
