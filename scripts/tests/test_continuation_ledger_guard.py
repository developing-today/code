import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from continuation_ledger_guard import assess_ledger


def receipt(pr):
    return {
        "pr": pr,
        "label": "audit:complete",
        "evidence_url": f"https://example.invalid/{pr}",
    }


class ContinuationLedgerGuardTests(unittest.TestCase):
    def assess(self, **overrides):
        values = dict(
            original_comments=2500,
            continuation_comments=213,
            packet_target="continuation",
            required_prs=[14206, 14322],
            receipts=[receipt(14206), receipt(14322)],
            linked_from_umbrella=True,
        )
        values.update(overrides)
        return assess_ledger(**values)

    def test_ready_continuation(self):
        self.assertEqual(self.assess()["status"], "ready")

    def test_ceilinged_original_target_blocks(self):
        result = self.assess(packet_target="original")
        self.assertIn("packet_still_targets_ceilinged_original", result["findings"])

    def test_continuation_reserve_blocks(self):
        result = self.assess(continuation_comments=2475)
        self.assertIn("continuation_near_comment_ceiling", result["findings"])

    def test_missing_receipt_blocks(self):
        result = self.assess(receipts=[receipt(14206)])
        self.assertIn("missing_receipt:14322", result["findings"])

    def test_duplicate_receipt_blocks(self):
        result = self.assess(receipts=[receipt(14206), receipt(14206), receipt(14322)])
        self.assertIn("duplicate_receipt:14206", result["findings"])

    def test_unexpected_receipt_blocks(self):
        result = self.assess(receipts=[receipt(14206), receipt(14322), receipt(999)])
        self.assertIn("unexpected_receipt:999", result["findings"])

    def test_receipt_needs_label_and_evidence(self):
        result = self.assess(receipts=[{"pr": 14206}, receipt(14322)])
        self.assertIn("receipt_missing_label:14206", result["findings"])
        self.assertIn("receipt_missing_evidence:14206", result["findings"])

    def test_unlinked_continuation_blocks(self):
        result = self.assess(linked_from_umbrella=False)
        self.assertIn("continuation_not_linked_from_umbrella", result["findings"])


if __name__ == "__main__":
    unittest.main()
