import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_dispatch_502_guard import judge_attempts, followup_channel_ok, run_verdict


class T(unittest.TestCase):
    def test_three_502_down(self):
        self.assertEqual(judge_attempts([502, 502, 502])[0], "down")

    def test_one_502_retry(self):
        self.assertEqual(judge_attempts([502])[0], "retry")

    def test_success_after_502(self):
        self.assertEqual(judge_attempts([502, 201])[0], "ok")

    def test_no_attempt_retry(self):
        self.assertEqual(judge_attempts([])[0], "retry")

    def test_same_service_followup_refused(self):
        self.assertFalse(followup_channel_ok("pm-dispatch /v1/tasks"))

    def test_independent_followup_ok(self):
        self.assertTrue(followup_channel_ok("github issue"))

    def test_silent_failure_named(self):
        self.assertEqual(run_verdict("down", False), "failure-silent")

    def test_green_only_on_dispatch(self):
        self.assertEqual(run_verdict("ok", False), "success")


if __name__ == "__main__":
    unittest.main()
