import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

import mcpx_deterministic_first as mdf
import oci_cloud_extension_gate as oci
import pool_promotion_gate as ppg
import usage_hub_cadence as uhc


class UsageHubCadence(unittest.TestCase):
    def test_fresh_card_gate_ready(self):
        v = uhc.classify(uhc.Card("go", age_minutes=30, percent_used=40))
        self.assertTrue(v["gate_ready"])
        self.assertFalse(v["stale"])
        self.assertEqual(v["actions"], [])
        self.assertEqual(v["source"], "dated-manual-read")

    def test_wall_and_85_percent_immediate(self):
        self.assertTrue(uhc.classify(
            uhc.Card("a", 10, wall_hit=True))["immediate_reread"])
        self.assertTrue(uhc.classify(
            uhc.Card("b", 10, percent_used=85))["immediate_reread"])
        self.assertFalse(uhc.classify(
            uhc.Card("c", 10, percent_used=84.9))["immediate_reread"])

    def test_daily_stale_and_gate_age(self):
        v = uhc.classify(uhc.Card("old", age_minutes=25 * 60))
        self.assertTrue(v["stale"])
        self.assertFalse(v["gate_ready"])
        self.assertIn("flag-stale", v["actions"])
        self.assertIn("reread-before-placement", v["actions"])

    def test_summary_and_validation(self):
        s = uhc.summarize([uhc.Card("x", 5, live_meter=True),
                           uhc.Card("y", 2000, percent_used=90)])
        self.assertEqual(s["immediate"], ["y"])
        self.assertEqual(s["stale"], ["y"])
        self.assertEqual(s["manual_only"], ["y"])
        with self.assertRaises(ValueError):
            uhc.Card("bad", age_minutes=-1)


class OciGate(unittest.TestCase):
    def test_payg_without_guardrails_refused(self):
        v = oci.verdict(oci.CloudState("live", payg_enabled=True,
                                       quotas_set=True))
        self.assertEqual(v["status"], "refused")
        self.assertEqual(v["missing"], ["budget-alert"])

    def test_blocked_needs_named_next_step(self):
        self.assertEqual(oci.verdict(
            oci.CloudState("restricted"))["status"], "blocked-unnamed")
        v = oci.verdict(oci.CloudState(
            "in-progress", blocker_next_step="escalate ticket CPCOE-29381"))
        self.assertEqual(v["status"], "blocked-escalated")

    def test_ready_then_complete(self):
        base = dict(quotas_set=True, budget_alert_set=True,
                    api_keys_ready=True)
        self.assertEqual(oci.verdict(oci.CloudState(
            "live", **base))["status"], "ready-to-provision")
        self.assertEqual(oci.verdict(oci.CloudState(
            "live", witness_nodes=2, **base))["status"],
            "provisioned-undocumented")
        self.assertEqual(oci.verdict(oci.CloudState(
            "live", witness_nodes=2, egress_patterns_documented=True,
            **base))["status"], "complete")


class PoolPromotion(unittest.TestCase):
    def setUp(self):
        self.inc = ppg.Seat("sonnet-high", 41, 1.64, 11.08)
        self.cand = ppg.Seat("sol-medium", 46, 0.36, 3.62)

    def test_leaderboard_gap_is_hypothesis_only(self):
        v = ppg.assess(self.inc, self.cand)
        self.assertEqual(v["verdict"], "hypothesis-only")
        self.assertEqual(v["gap"]["aa_delta"], 5)
        self.assertEqual(v["gap"]["evidence"], "external-leaderboard-only")

    def test_thin_and_stale_quota_blocked(self):
        thin = ppg.ControlledTest(2, 6, 2, 6, quota_reads_fresh=True)
        self.assertEqual(ppg.assess(self.inc, self.cand, thin)["verdict"],
                         "hypothesis-only")
        stale = ppg.ControlledTest(6, 6, 6, 5, quota_reads_fresh=False)
        self.assertEqual(ppg.assess(self.inc, self.cand, stale)["verdict"],
                         "blocked-stale-quota")

    def test_directional_promote_retire(self):
        d = ppg.ControlledTest(3, 3, 3, 2, quota_reads_fresh=True)
        self.assertEqual(ppg.assess(self.inc, self.cand, d)["verdict"],
                         "directional")
        p = ppg.ControlledTest(6, 6, 6, 5, quota_reads_fresh=True)
        self.assertEqual(ppg.assess(self.inc, self.cand, p)["verdict"],
                         "promote")
        r = ppg.ControlledTest(6, 6, 3, 6, quota_reads_fresh=True)
        self.assertEqual(ppg.assess(self.inc, self.cand, r)["verdict"],
                         "retire-flag")


class McpxDeterministicFirst(unittest.TestCase):
    def test_order_deterministic_provider_model(self):
        items = [mdf.Item("model-half", deterministic_done=True),
                 mdf.Item("provider", deterministic_done=False,
                          is_provider_decision=True),
                 mdf.Item("search-tags", deterministic_done=False,
                          has_model_half=False)]
        self.assertEqual(mdf.order(items),
                         ["search-tags", "provider", "model-half"])

    def test_model_refused_until_deterministic_done(self):
        pending = mdf.Item("tool-search", deterministic_done=False)
        self.assertFalse(mdf.may_start(pending, "model")["allowed"])
        done = mdf.Item("tool-search", deterministic_done=True)
        self.assertTrue(mdf.may_start(done, "model")["allowed"])
        search = mdf.Item("search", deterministic_done=True,
                          has_model_half=False)
        self.assertFalse(mdf.may_start(search, "model")["allowed"])

    def test_summary(self):
        s = mdf.summarize([mdf.Item("a", False), mdf.Item("b", True)])
        self.assertEqual(s["deterministic_pending"], ["a"])
        self.assertEqual(s["model_ready"], ["b"])


if __name__ == "__main__":
    unittest.main()
