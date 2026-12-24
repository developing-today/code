import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from awscli_pin_pairing_guard import pairing_satisfied, removal_decision


class T(unittest.TestCase):
    def test_recorded_skew(self):
        r = pairing_satisfied("1.44.21", "1.43.79", "0.19.2")
        self.assertEqual(r["verdict"], "skewed")
        self.assertEqual(len(r["problems"]), 2)

    def test_consistent(self):
        self.assertEqual(
            pairing_satisfied("1.44.21", "1.42.31", "0.16.0")["verdict"], "consistent"
        )

    def test_s3transfer_upper_bound_exclusive(self):
        self.assertEqual(
            pairing_satisfied("1.44.21", "1.42.31", "0.17.0")["verdict"], "skewed"
        )

    def test_botocore_exact_not_range(self):
        self.assertEqual(
            pairing_satisfied("1.44.21", "1.42.32", "0.16.0")["verdict"], "skewed"
        )

    def test_unknown_awscli_never_inferred(self):
        self.assertEqual(
            pairing_satisfied("1.45.0", "1.43.79", "0.19.2")["verdict"],
            "unknown_pairing",
        )

    def test_remove_only_consistent_at_current_pin(self):
        ok = pairing_satisfied("1.44.21", "1.42.31", "0.16.5")
        self.assertEqual(
            removal_decision(ok, "rev1", "rev1")["action"], "remove_overlay"
        )

    def test_stale_pin_evidence_keeps_overlay(self):
        ok = pairing_satisfied("1.44.21", "1.42.31", "0.16.5")
        d = removal_decision(ok, "rev2", "rev1")
        self.assertEqual(d["action"], "keep_overlay")
        self.assertEqual(d["reason"], "stale_pin_evidence")

    def test_no_measurement_keeps_overlay(self):
        self.assertEqual(removal_decision(None, "rev1", None)["action"], "keep_overlay")


if __name__ == "__main__":
    unittest.main()
