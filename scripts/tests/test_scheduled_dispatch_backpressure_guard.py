import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from scheduled_dispatch_backpressure_guard import evaluate

OK = {
    "active_sessions": 10,
    "session_cap": 200,
    "launching": True,
    "enqueue_failures": 0,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_unknown(self):
        self.assertIn("saturation-unknown", evaluate(dict(OK, session_cap=None)))

    def test_launching_at_cap(self):
        self.assertIn("launching-at-cap", evaluate(dict(OK, active_sessions=200)))

    def test_not_launching_at_cap_ok(self):
        self.assertEqual(evaluate(dict(OK, active_sessions=200, launching=False)), [])

    def test_no_backoff(self):
        f = evaluate(dict(OK, enqueue_failures=2, retry_jitter=True))
        self.assertIn("enqueue-failure-no-backoff", f)

    def test_backoff_too_short(self):
        f = evaluate(dict(OK, enqueue_failures=1, backoff_seconds=5, retry_jitter=True))
        self.assertIn("backoff-too-short", f)

    def test_retry_without_jitter(self):
        f = evaluate(dict(OK, enqueue_failures=1, backoff_seconds=60))
        self.assertIn("retry-without-jitter", f)

    def test_silent_drop_and_shed(self):
        f = evaluate(dict(OK, dropped_silently=1, shed_without_signal=True))
        self.assertIn("silent-drop", f)
        self.assertIn("shed-without-signal", f)


if __name__ == "__main__":
    unittest.main()
