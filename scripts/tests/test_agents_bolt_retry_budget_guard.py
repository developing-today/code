import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from agents_bolt_retry_budget_guard import evaluate


class T(unittest.TestCase):
    def test_clean_retry(self):
        a = [{"status": 502}, {"status": 200, "token_reminted": True, "delay_s": 5}]
        self.assertEqual(evaluate(a), [])

    def test_budget_exceeded(self):
        self.assertIn(
            "retry-budget-exceeded",
            evaluate([{"status": 502, "upstream_tracked": True}] * 4),
        )

    def test_retry_without_remint(self):
        a = [{"status": 502}, {"status": 502, "delay_s": 5, "upstream_tracked": True}]
        self.assertIn("retry-without-token-remint:1", evaluate(a))

    def test_retry_without_backoff(self):
        a = [{"status": 502}, {"status": 200, "token_reminted": True}]
        self.assertIn("retry-without-backoff:1", evaluate(a))

    def test_backoff_not_monotonic(self):
        a = [
            {"status": 502},
            {"status": 502, "token_reminted": True, "delay_s": 30},
            {"status": 200, "token_reminted": True, "delay_s": 5},
        ]
        self.assertIn("backoff-not-monotonic:2", evaluate(a))

    def test_continued_after_remint_401(self):
        a = [
            {"status": 502},
            {"status": 401, "token_reminted": True, "delay_s": 5},
            {"status": 200, "token_reminted": True, "delay_s": 10},
        ]
        self.assertIn("continued-after-remint-401", evaluate(a))

    def test_retried_nonretryable(self):
        a = [{"status": 403}, {"status": 200, "token_reminted": True, "delay_s": 5}]
        self.assertIn("retried-nonretryable-status:403", evaluate(a))

    def test_terminal_502_untracked(self):
        a = [{"status": 502}, {"status": 502, "token_reminted": True, "delay_s": 5}]
        self.assertIn("terminal-502-without-upstream-track", evaluate(a))


if __name__ == "__main__":
    unittest.main()
