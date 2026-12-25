import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import ai_gateway_scope_guard as guard


class GatewayGuardTest(unittest.TestCase):
    def plan(self):
        return copy.deepcopy(guard.GOOD_PLAN)

    def test_good_plan_clean(self):
        self.assertEqual(guard.evaluate(self.plan()), [])

    def test_general_inference_refused(self):
        p = self.plan()
        p["uses"] = ["grounded-search", "chat-completions"]
        self.assertTrue(any("out of scope" in f for f in guard.evaluate(p)))

    def test_token_scope_enforced(self):
        p = self.plan()
        p["token_scope"] = "account-admin"
        self.assertTrue(any("inference-scoped" in f for f in guard.evaluate(p)))

    def test_living_doc_required(self):
        p = self.plan()
        p["living_doc"] = None
        self.assertTrue(any("living document" in f for f in guard.evaluate(p)))

    def test_register_entry_required(self):
        p = self.plan()
        p["register_entry"] = None
        self.assertTrue(any("register" in f for f in guard.evaluate(p)))

    def test_unknown_state_named(self):
        p = self.plan()
        p["state"] = "done-ish"
        self.assertTrue(any("unknown" in f for f in guard.evaluate(p)))

    def test_terminal_needs_recorded_decision(self):
        p = self.plan()
        p["state"] = "parked"
        self.assertTrue(any("recorded" in f for f in guard.evaluate(p)))
        p["terminal_decision_recorded"] = True
        self.assertEqual(guard.evaluate(p), [])

    def test_follow_on_must_be_filed(self):
        p = self.plan()
        p["follow_on_unfiled"] = True
        self.assertTrue(any("follow-on" in f for f in guard.evaluate(p)))


if __name__ == "__main__":
    unittest.main()
