import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from laptop_agent_response_guard import evaluate

OK = {"status": "ok", "exit_code": 0, "client_version": "1.2",
      "binary_version": "1.2"}

class T(unittest.TestCase):
    def test_ok(self): self.assertEqual(evaluate(OK), [])
    def test_ok_nonzero_exit(self):
        self.assertIn("ok-status-nonzero-exit",
                      evaluate(dict(OK, exit_code=1)))
    def test_error_zero_exit(self):
        f = evaluate(dict(OK, status="error", stderr_surfaced=True))
        self.assertIn("error-status-zero-exit", f)
    def test_truncated_accepted(self):
        self.assertIn("malformed-body-accepted",
                      evaluate(dict(OK, body_truncated=True,
                                    accepted_as_result=True)))
    def test_unparseable_rejected_ok(self):
        self.assertEqual(evaluate(dict(OK, body_unparseable=True)), [])
    def test_stderr_dropped(self):
        f = evaluate(dict(OK, status="error", exit_code=2))
        self.assertIn("stderr-dropped-on-failure", f)
    def test_timeout_ok(self):
        self.assertIn("timeout-reported-ok",
                      evaluate(dict(OK, timed_out=True)))
    def test_version_skew(self):
        self.assertIn("version-skew-unsurfaced",
                      evaluate(dict(OK, binary_version="1.3")))
        self.assertEqual(evaluate(dict(OK, binary_version="1.3",
                                       skew_surfaced=True)), [])

if __name__ == "__main__":
    unittest.main()
