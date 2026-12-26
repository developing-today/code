import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from restic_check_guard import classify_restic_check as f


class T(unittest.TestCase):
    def test_verified(self):
        self.assertTrue(
            f(exit_code=0, output_captured=True, output="ok")["may_proceed_to_next_leg"]
        )

    def test_discarded(self):
        self.assertEqual(
            f(exit_code=1, output_captured=False)["kind"], "unknown_output_discarded"
        )

    def test_transient(self):
        self.assertEqual(
            f(exit_code=1, output_captured=True, output="i/o timeout")["kind"],
            "transient_read",
        )

    def test_integrity(self):
        self.assertEqual(
            f(exit_code=1, output_captured=True, output="pack id does not match")[
                "kind"
            ],
            "integrity",
        )

    def test_unknown(self):
        self.assertEqual(
            f(exit_code=1, output_captured=True, output="boom")["kind"], "unknown"
        )

    def test_destructive_refused(self):
        self.assertIn(
            "destructive_repair_without_integrity_evidence",
            f(
                exit_code=1,
                output_captured=True,
                output="timeout",
                destructive_repair_proposed=True,
            )["findings"],
        )

    def test_credentials(self):
        self.assertIn(
            "credentials_logged",
            f(
                exit_code=0,
                output_captured=True,
                output="ok",
                credentials_in_output=True,
            )["findings"],
        )

    def test_snapshots(self):
        self.assertIn(
            "snapshots_not_intact",
            f(
                exit_code=1,
                output_captured=True,
                output="timeout",
                snapshots_intact=False,
            )["findings"],
        )


if __name__ == "__main__":
    unittest.main()
