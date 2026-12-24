import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from conductor_identity_guard import assess_conductor_identity as f


class T(unittest.TestCase):
    def base(self, **k):
        d = dict(
            resolved_identity="fleet-conductor",
            enrolled=True,
            profile_matches=True,
            lane_identities=["oc-code-06", "code-f"],
        )
        d.update(k)
        return f(**d)

    def test_ready(self):
        self.assertEqual(self.base()["status"], "ready")

    def test_lane_identity(self):
        self.assertIn(
            "resolved_lane_identity:code-f",
            self.base(resolved_identity="code-f")["findings"],
        )

    def test_none(self):
        self.assertIn(
            "no_identity_resolved", self.base(resolved_identity=None)["findings"]
        )

    def test_unexpected(self):
        self.assertTrue(
            any(
                x.startswith("unexpected_identity")
                for x in self.base(resolved_identity="other")["findings"]
            )
        )

    def test_not_enrolled(self):
        self.assertIn(
            "conductor_identity_not_enrolled", self.base(enrolled=False)["findings"]
        )

    def test_profile(self):
        self.assertIn(
            "scheduled_task_not_under_conductor_profile",
            self.base(profile_matches=False)["findings"],
        )

    def test_escalate(self):
        self.assertIn(
            "dispatch_withheld_repeatedly_escalate",
            self.base(withheld_cycles=3)["findings"],
        )

    def test_expected_is_lane(self):
        self.assertIn(
            "expected_identity_is_a_lane_identity",
            self.base(expected_identity="code-f", resolved_identity="code-f")[
                "findings"
            ],
        )


if __name__ == "__main__":
    unittest.main()
