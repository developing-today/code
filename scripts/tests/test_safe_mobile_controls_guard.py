import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from safe_mobile_controls_guard import evaluate

OK = {
    "note_default_visibility": "private",
    "public_mirror": True,
    "mirror_explicit": True,
    "overwrites_blocked_parked": True,
    "blocked_parked_guard": True,
    "score_set": True,
    "score_mapping_applied": True,
    "destructive": True,
    "confirmed": True,
    "priority_set": True,
    "priority": "high",
    "offline_retried": True,
    "idempotency_key": "k1",
    "control_applied": True,
    "authenticated": True,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_0(self):
        self.assertIn(
            "note-not-private-by-default",
            evaluate(dict(OK, **{"note_default_visibility": "public"})),
        )

    def test_1(self):
        self.assertIn(
            "public-mirror-not-explicit",
            evaluate(dict(OK, **{"mirror_explicit": False})),
        )

    def test_2(self):
        self.assertIn(
            "blocked-parked-overwritten",
            evaluate(dict(OK, **{"blocked_parked_guard": False})),
        )

    def test_3(self):
        self.assertIn(
            "score-mapping-bypassed",
            evaluate(dict(OK, **{"score_mapping_applied": False})),
        )

    def test_4(self):
        self.assertIn(
            "destructive-unconfirmed", evaluate(dict(OK, **{"confirmed": False}))
        )

    def test_5(self):
        self.assertIn(
            "priority-out-of-bounds", evaluate(dict(OK, **{"priority": "urgent"}))
        )

    def test_6(self):
        self.assertIn(
            "offline-retry-not-idempotent",
            evaluate(dict(OK, **{"idempotency_key": None})),
        )

    def test_7(self):
        self.assertIn(
            "unauthenticated-control", evaluate(dict(OK, **{"authenticated": False}))
        )


if __name__ == "__main__":
    unittest.main()
