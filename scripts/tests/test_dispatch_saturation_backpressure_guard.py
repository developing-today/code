import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from dispatch_saturation_backpressure_guard import validate


class T(unittest.TestCase):
    def test_0_ok(self):
        got = validate({"session_cap": 8, "active_sessions": 3, "queue_depth": 2})
        exp = []
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_1_cap(self):
        got = validate({"active_sessions": 1, "queue_depth": 0})
        exp = ["session cap"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_2_active(self):
        got = validate({"session_cap": 8, "queue_depth": 0})
        exp = ["active session"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_3_launch(self):
        got = validate(
            {
                "session_cap": 8,
                "active_sessions": 8,
                "queue_depth": 1,
                "launch_attempted": True,
                "backpressure_applied": True,
                "retry_after_s": 60,
            }
        )
        exp = ["launch attempted"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_4_bp(self):
        got = validate({"session_cap": 8, "active_sessions": 9, "queue_depth": 1})
        exp = ["without backpressure"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_5_retry(self):
        got = validate(
            {
                "session_cap": 8,
                "active_sessions": 1,
                "queue_depth": 0,
                "backpressure_applied": True,
            }
        )
        exp = ["retry-after"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_6_dup(self):
        got = validate(
            {
                "session_cap": 8,
                "active_sessions": 1,
                "queue_depth": 0,
                "duplicate_launch": True,
            }
        )
        exp = ["duplicate launch"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_7_fail(self):
        got = validate(
            {
                "session_cap": 8,
                "active_sessions": 1,
                "queue_depth": 0,
                "launch_failed": True,
            }
        )
        exp = ["failure unnamed"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)


if __name__ == "__main__":
    unittest.main()
