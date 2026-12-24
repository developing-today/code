"""GitHub intake triage tests (#1480)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "github_intake_triage.py"
spec = importlib.util.spec_from_file_location("github_intake_triage", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

Event = mod.Event


class IntakeTest(unittest.TestCase):
    def test_watermark_excludes_at_and_below(self):
        events = [Event("issue", "code", 1, 1, 90), Event("issue", "code", 2, 2, 91)]
        selected = mod.select_new(events, {"code": 90})
        self.assertEqual([e.number for e in selected["events"]], [2])
        self.assertEqual(selected["watermarks"], {"code": 91})

    def test_duplicate_event_processed_once(self):
        event = Event("issue", "code", 1, 7, 100, text="bug")
        selected = mod.select_new([event, event], {})
        self.assertEqual(len(selected["events"]), 1)

    def test_per_repo_watermarks_independent(self):
        events = [Event("issue", "code", 1, 1, 50), Event("issue", "nix", 1, 1, 50)]
        selected = mod.select_new(events, {"code": 60})
        self.assertEqual([e.repo for e in selected["events"]], ["nix"])
        self.assertEqual(selected["watermarks"], {"code": 60, "nix": 50})

    def test_high_and_low_assessment(self):
        high = mod.assess_issue(Event("issue", "code", 1, 1, 1, text="security outage"))
        self.assertEqual((high["priority"], high["horizon"]), ("high", "now"))
        low = mod.assess_issue(Event("issue", "code", 2, 2, 2, text="docs typo"))
        self.assertEqual((low["priority"], low["horizon"]), ("low", "later"))
        self.assertIn("priority/low", low["labels"])

    def test_decision_routes_to_owner(self):
        result = mod.assess_issue(
            Event("issue", "code", 3, 3, 3, text="should we decide this")
        )
        self.assertEqual(result["route"], "needs-owner")

    def test_owner_comment_is_directive_with_priority(self):
        result = mod.route_comment(
            Event(
                "comment",
                "code",
                1,
                9,
                9,
                author_is_owner=True,
                text="bump to priority/high please",
            )
        )
        self.assertTrue(result["directive"])
        self.assertEqual(result["priority_change"], "high")
        self.assertEqual(result["route"], "owning-lane")

    def test_other_comment_state_signals(self):
        fixed = mod.route_comment(Event("comment", "code", 1, 9, 9, text="this landed"))
        self.assertEqual(fixed["state_signal"], "possibly-fixed")
        plain = mod.route_comment(Event("comment", "code", 1, 10, 10, text="thanks"))
        self.assertEqual(plain["route"], "record")


if __name__ == "__main__":
    unittest.main()
