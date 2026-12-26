import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from managed_comment_recovery_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_marker(self):
        self.assertIn(
            "no-stable-marker", evaluate(dict(OK, **{"stable_marker": False}))
        )

    def test_id(self):
        self.assertIn(
            "update-without-known-id", evaluate(dict(OK, **{"known_id_update": False}))
        )

    def test_role(self):
        self.assertIn(
            "role-not-serialized", evaluate(dict(OK, **{"role_serialized": False}))
        )

    def test_recreate(self):
        self.assertIn(
            "recreate-without-marker-search",
            evaluate(dict(OK, **{"recreate_without_marker_search": True})),
        )

    def test_readback(self):
        self.assertIn(
            "no-verify-readback", evaluate(dict(OK, **{"verify_readback": False}))
        )

    def test_conflict(self):
        self.assertIn(
            "conflict-silently-overwritten",
            evaluate(dict(OK, **{"conflict_silently_overwritten": True})),
        )

    def test_once(self):
        self.assertIn(
            "exactly-once-claimed", evaluate(dict(OK, **{"exactly_once_claimed": True}))
        )


if __name__ == "__main__":
    unittest.main()
