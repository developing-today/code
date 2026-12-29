import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from serve_content_target_routing_guard import evaluate

OK = {
    "content_target_carried": True,
    "content_target_validated": True,
    "content_target_routed": True,
    "per_listener_selection": True,
    "unknown_target_action": "refuse",
    "target_authorized_for_listener": True,
    "served": True,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_not_carried(self):
        self.assertIn(
            "content-target-not-carried",
            evaluate(dict(OK, content_target_carried=False)),
        )

    def test_unvalidated(self):
        self.assertIn(
            "content-target-unvalidated",
            evaluate(dict(OK, content_target_validated=False)),
        )

    def test_unrouted(self):
        self.assertIn(
            "content-target-unrouted",
            evaluate(dict(OK, content_target_routed=False, served=False)),
        )

    def test_no_listener_selection(self):
        self.assertIn(
            "listener-selection-missing",
            evaluate(dict(OK, per_listener_selection=False)),
        )

    def test_unknown_defaults(self):
        self.assertIn(
            "unknown-target-defaults",
            evaluate(dict(OK, unknown_target_action="default")),
        )

    def test_unauthorized(self):
        self.assertIn(
            "target-unauthorized",
            evaluate(dict(OK, target_authorized_for_listener=False)),
        )

    def test_served_before_routing(self):
        self.assertIn(
            "served-before-routing",
            evaluate(dict(OK, content_target_routed=False, served=True)),
        )


if __name__ == "__main__":
    unittest.main()
