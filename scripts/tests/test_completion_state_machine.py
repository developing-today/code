import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from completion_state_machine import Completion, CompletionError

ALLOW = frozenset({"pr:1", "issue:2", "queue:3"})
PLAN = [
    "merge_pr",
    "verify_merge",
    "close_issues",
    "verify_closure",
    "close_queue_item",
]


def prepared():
    c = Completion("item-1", ALLOW, ())
    c.prepare(["pr:1", "issue:2", "queue:3"], PLAN)
    return c


class CompletionStateMachineTest(unittest.TestCase):
    def test_happy_path_completes_without_webhook(self):
        c = prepared()
        self.assertEqual(c.execute(lambda e: None), "completed")
        self.assertFalse(c.report()["webhook_required"])
        self.assertEqual(c.report()["remaining"], [])

    def test_resource_outside_allowlist_refused(self):
        c = Completion("item-1", ALLOW, ())
        with self.assertRaises(CompletionError):
            c.prepare(["pr:99"], PLAN)

    def test_effect_outside_policy_set_refused(self):
        c = Completion("item-1", ALLOW, ())
        with self.assertRaises(CompletionError):
            c.prepare(["pr:1"], ["merge_pr", "delete_branch"])

    def test_merge_without_verification_refused(self):
        c = Completion("item-1", ALLOW, ())
        with self.assertRaises(CompletionError):
            c.prepare(["pr:1"], ["merge_pr", "close_queue_item"])

    def test_out_of_order_effects_refused(self):
        c = Completion("item-1", ALLOW, ())
        with self.assertRaises(CompletionError):
            c.prepare(["pr:1"], ["verify_merge", "merge_pr"])

    def test_partial_effects_stay_recoverable(self):
        c = prepared()

        def fail_close(effect):
            if effect == "close_issues":
                raise RuntimeError("closure failed")

        self.assertEqual(c.execute(fail_close), "completing")
        report = c.report()
        self.assertEqual(report["landed"], ["merge_pr", "verify_merge"])
        self.assertIn("close_issues", report["failures"])

    def test_recovery_never_repeats_landed_effects(self):
        c = prepared()
        calls = []

        def flaky(effect):
            calls.append(effect)
            if effect == "close_issues" and calls.count("close_issues") == 1:
                raise RuntimeError("boom")

        c.execute(flaky)
        self.assertEqual(c.execute(flaky), "completed")
        self.assertEqual(calls.count("merge_pr"), 1)
        self.assertEqual(calls.count("verify_merge"), 1)

    def test_abort_after_landing_refused(self):
        c = prepared()
        c.execute(
            lambda e: (
                (_ for _ in ()).throw(RuntimeError("x"))
                if e == "verify_merge"
                else None
            )
        )
        with self.assertRaises(CompletionError):
            c.abort()


if __name__ == "__main__":
    unittest.main()
