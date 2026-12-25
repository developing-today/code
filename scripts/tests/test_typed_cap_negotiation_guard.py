import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from typed_cap_negotiation_guard import check_negotiation

KNOWN = {"fs.read", "fs.write", "net.http"}


class NegotiationTests(unittest.TestCase):
    def test_full_grant_ok(self):
        self.assertEqual(
            check_negotiation(["fs.read"], ["fs.read"], KNOWN, profile_version=2), []
        )

    def test_acknowledged_downgrade_ok(self):
        self.assertEqual(
            check_negotiation(
                ["fs.read", "net.http"], ["fs.read"], KNOWN, downgrade_ack=True
            ),
            [],
        )

    def test_granted_not_requested_named(self):
        self.assertIn(
            "granted-not-requested:fs.write",
            check_negotiation(["fs.read"], ["fs.read", "fs.write"], KNOWN),
        )

    def test_unknown_granted_named(self):
        self.assertIn(
            "unknown-cap-granted:gpu.raw",
            check_negotiation(["gpu.raw"], ["gpu.raw"], KNOWN),
        )

    def test_unknown_not_denied_named(self):
        self.assertIn(
            "unknown-cap-not-denied:gpu.raw",
            check_negotiation(["gpu.raw"], [], KNOWN, downgrade_ack=True),
        )
        self.assertEqual(
            check_negotiation(["gpu.raw"], [], KNOWN, denied=["gpu.raw"]), []
        )

    def test_required_silently_dropped_named(self):
        self.assertIn(
            "required-cap-silently-dropped:fs.read",
            check_negotiation(["fs.read"], [], KNOWN, required=["fs.read"]),
        )

    def test_unacknowledged_downgrade_named(self):
        self.assertIn(
            "downgrade-not-acknowledged:net.http",
            check_negotiation(["fs.read", "net.http"], ["fs.read"], KNOWN),
        )

    def test_duplicate_and_version_named(self):
        got = check_negotiation(
            ["fs.read", "fs.read"], ["fs.read"], KNOWN, profile_version=9
        )
        self.assertIn("duplicate-request:fs.read", got)
        self.assertIn("unsupported-profile-version:9", got)


if __name__ == "__main__":
    unittest.main()
