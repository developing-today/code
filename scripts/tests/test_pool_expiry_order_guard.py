import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pool_expiry_order_guard import assess_order


class PoolExpiryOrderGuardTests(unittest.TestCase):
    def test_ordered_chain_ready(self):
        result = assess_order(
            chains=[{"name": "scout", "order": ["deepseek-flash-plan", "beam-plan"]}],
            resets={
                "deepseek-flash-plan": "2026-12-02T23:44:41Z",
                "beam-plan": "2026-12-03T03:02:35Z",
            },
        )
        self.assertEqual(result["status"], "ready")

    def test_inversion_actionable(self):
        result = assess_order(
            chains=[{"name": "scout", "order": ["beam-plan", "deepseek-flash-plan"]}],
            resets={
                "deepseek-flash-plan": "2026-12-02T23:44:41Z",
                "beam-plan": "2026-12-03T03:02:35Z",
            },
        )
        self.assertEqual(result["status"], "actionable")
        self.assertTrue(result["edit_authorized"])

    def test_reserve_mismatch_is_note(self):
        result = assess_order(
            chains=[{"name": "summit", "order": ["opus-plan", "sol-plan"]}],
            resets={
                "opus-plan": "2026-12-08T00:00:00Z",
                "sol-plan": "2026-12-03T00:00:00Z",
            },
            reserve_plans=["sol-plan"],
        )
        self.assertEqual(result["status"], "ready")
        self.assertTrue(result["notes"][0].startswith("reserve_policy_override:"))

    def test_prerequisite_blocks_edit(self):
        result = assess_order(
            chains=[{"name": "specialist", "order": ["argon-plan", "spark-plan"]}],
            resets={
                "spark-plan": "2026-12-03T03:02:35Z",
                "argon-plan": "2026-12-08T06:05:47Z",
            },
            prerequisites={"1672": False},
        )
        self.assertEqual(result["status"], "blocked_by_prerequisite")
        self.assertFalse(result["edit_authorized"])

    def test_missing_reset_unknown(self):
        result = assess_order(
            chains=[{"name": "x", "order": ["a", "b"]}],
            resets={"a": "2026-12-03T00:00:00Z"},
        )
        self.assertEqual(result["status"], "unknown")
        self.assertIn("missing_reset:x:b", result["unknowns"])

    def test_invalid_reset_unknown(self):
        result = assess_order(
            chains=[{"name": "x", "order": ["a"]}], resets={"a": "soon"}
        )
        self.assertIn("invalid_or_missing_reset:a", result["unknowns"])

    def test_stale_measurement_unknown(self):
        result = assess_order(
            chains=[],
            resets={},
            measured_at="2026-12-02T00:00:00Z",
            now="2026-12-04T00:00:01Z",
        )
        self.assertIn("stale_measurement", result["unknowns"])

    def test_duplicate_plan_finding(self):
        result = assess_order(
            chains=[{"name": "x", "order": ["a", "a"]}],
            resets={"a": "2026-12-03T00:00:00Z"},
        )
        self.assertIn("duplicate_plan:x", result["findings"])


if __name__ == "__main__":
    unittest.main()
