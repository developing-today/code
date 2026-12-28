#!/usr/bin/env python3
"""Named text oracle for settled design defaults in component records.

The oracle is the component contract itself: a default must be explicit,
traceable to its existing rationale, and state whether this document changes
runtime behavior. This test does not assert production queue behavior.

Run: python3 -I test_design_decisions.py
"""

from __future__ import annotations

import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
COMPONENT = (
    HERE.parent / "components" / "9209-leases-fencing-outbox-direct-completion.md"
)


class TestBatchClaimDefault(unittest.TestCase):
    def test_batch_claim_cap_default_is_explicit_and_measurement_gated(self):
        text = COMPONENT.read_text(encoding="utf-8")
        self.assertTrue(
            "**Chosen default:** `BATCH_CLAIM_MAX = 5`" in text,
            "the component must state the chosen cap",
        )
        self.assertTrue(
            "measured supervision or performance evidence" in text,
            "a later cap change must be grounded in measurement",
        )
        self.assertTrue(
            "This is a design default only; runtime claim behavior is unchanged."
            in text,
            "a design choice must not imply a live behavior change",
        )


if __name__ == "__main__":
    unittest.main()
