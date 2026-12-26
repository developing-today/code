import unittest
from multiplexed_stream_pool_guard import evaluate

OK = {
    "mode": "mux",
    "multiplexed": True,
    "connections": 1,
    "max_inflight_streams": 10,
    "head_of_line_isolation": True,
    "reconnect_backoff": True,
    "stream_deadline_ms": 1000,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_percall(self):
        self.assertIn(
            "http-per-call-not-multiplexed", evaluate({**OK, "mode": "http-per-call"})
        )

    def test_pool(self):
        self.assertIn("connection-pool-too-large", evaluate({**OK, "connections": 50}))

    def test_unbounded(self):
        self.assertIn("inflight-unbounded", evaluate({**OK, "max_inflight_streams": 0}))

    def test_hol(self):
        self.assertIn(
            "head-of-line-blocking", evaluate({**OK, "head_of_line_isolation": False})
        )

    def test_backoff(self):
        self.assertIn(
            "reconnect-without-backoff", evaluate({**OK, "reconnect_backoff": False})
        )

    def test_fallback(self):
        self.assertIn(
            "silent-per-call-fallback", evaluate({**OK, "fallback": "per-call"})
        )

    def test_deadline(self):
        self.assertIn(
            "stream-deadline-undeclared", evaluate({**OK, "stream_deadline_ms": None})
        )


if __name__ == "__main__":
    unittest.main()
