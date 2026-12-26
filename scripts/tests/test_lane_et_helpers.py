import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from atlas_query_params import resolve
from dynamic_function_swap import Candidate, decide
from jurisdiction_store_select import Store, select
from pm_apps_service_gate import EXPECTED_PORTS, Server, classify, summarize


def server(name, **kw):
    base = dict(
        port=EXPECTED_PORTS[name],
        flake_unit_serves=True,
        data_home_bound=True,
        backup_covered=True,
        hand_unit_retired=True,
    )
    base.update(kw)
    return Server(name, **base)


class PmAppsGate(unittest.TestCase):
    def test_serving_is_not_reboot_proof(self):
        self.assertEqual(
            classify(server("grist"))["claim"],
            "serving-awaiting-reboot-proof",
        )

    def test_acceptance_needs_all_four_reboot_proven(self):
        all4 = [server(n, reboot_proven=True) for n in EXPECTED_PORTS]
        self.assertTrue(summarize(all4)["acceptance_met"])
        self.assertFalse(summarize(all4[:3])["acceptance_met"])
        self.assertEqual(summarize(all4[:3])["missing"], ["ready-for-agent"])

    def test_orphaned_data_and_early_retirement_block(self):
        v = classify(server("kaneo", data_home_bound=False))
        self.assertEqual(v["claim"], "not-ready")
        self.assertIn("data-home-orphaned", v["problems"])
        v = classify(server("pad", flake_unit_serves=False))
        self.assertIn("hand-unit-retired-before-proof", v["problems"])

    def test_wrong_port_and_unknown_server(self):
        self.assertIn("wrong-port", classify(server("grist", port=1))["problems"])
        with self.assertRaises(ValueError):
            Server(
                "nope",
                port=1,
                flake_unit_serves=True,
                data_home_bound=True,
                backup_covered=True,
                hand_unit_retired=False,
            )


class JurisdictionSelect(unittest.TestCase):
    STORES = [Store("s1", "u1", "US"), Store("s2", "u1", "EU"), Store("s3", "u2", "US")]

    def test_exact_jurisdiction_allows_own_store(self):
        v = select(self.STORES, user_id="u1", jurisdiction="EU")
        self.assertEqual((v["decision"], v["store_id"]), ("allow", "s2"))

    def test_wrong_jurisdiction_denied_not_rerouted(self):
        v = select(self.STORES, user_id="u2", jurisdiction="EU")
        self.assertEqual((v["decision"], v["reason"]), ("deny", "wrong-jurisdiction"))

    def test_unknown_jurisdiction_fails_closed(self):
        for j in (None, ""):
            v = select(self.STORES, user_id="u1", jurisdiction=j)
            self.assertEqual(v["reason"], "unknown-jurisdiction")

    def test_ambiguous_and_missing_user_denied(self):
        dup = self.STORES + [Store("s4", "u1", "US")]
        self.assertEqual(
            select(dup, user_id="u1", jurisdiction="US")["reason"],
            "ambiguous-stores",
        )
        self.assertEqual(
            select(self.STORES, user_id="u9", jurisdiction="US")["reason"],
            "no-store-for-user",
        )


class AtlasQueryParams(unittest.TestCase):
    def test_defaults_logged_with_versioned_set(self):
        r = resolve()
        self.assertEqual(r["default_set"], "defaults-v1")
        self.assertEqual(r["vector"]["rrf_k"], 60)
        self.assertEqual(r["active_signals"], ["dense", "bm25", "splade"])

    def test_explicit_zero_weight_removes_signal(self):
        r = resolve({"weight_bm25": 0})
        self.assertEqual(r["active_signals"], ["dense", "splade"])

    def test_raw_preset(self):
        r = resolve({"expand_n": 5}, raw=True)
        self.assertEqual(r["stages"], {"planner": "off", "spell": "off"})
        self.assertEqual(r["vector"]["expand_n"], 0)

    def test_unknown_knob_and_bad_values_rejected(self):
        with self.assertRaises(ValueError):
            resolve({"rrf-k": 10})  # typo must not fall back to defaults
        with self.assertRaises(ValueError):
            resolve({"per_shard_top_k": 0})
        with self.assertRaises(ValueError):
            resolve({"weight_dense": -1})


class DynamicFunctionSwap(unittest.TestCase):
    def cand(self, **kw):
        base = dict(
            server_compiled=True,
            interface_hash="h1",
            expected_interface_hash="h1",
            budget_ms=50,
        )
        base.update(kw)
        return Candidate("fn", **base)

    def test_swap_at_tick_boundary(self):
        v = decide(self.cand(), at_tick_boundary=True)
        self.assertEqual(v["decision"], "swap")

    def test_precompiled_user_code_refused(self):
        v = decide(self.cand(server_compiled=False), at_tick_boundary=True)
        self.assertEqual(
            (v["decision"], v["reason"]), ("refuse", "not-server-compiled")
        )

    def test_interface_mismatch_keeps_previous(self):
        v = decide(self.cand(interface_hash="h2"), at_tick_boundary=True)
        self.assertEqual(v["decision"], "keep-previous")

    def test_no_budget_and_mid_tick(self):
        v = decide(self.cand(budget_ms=None), at_tick_boundary=True)
        self.assertEqual(v["reason"], "no-isolation-budget")
        v = decide(self.cand(), at_tick_boundary=False)
        self.assertEqual(
            (v["decision"], v["reason"]), ("keep-previous", "await-tick-boundary")
        )


if __name__ == "__main__":
    unittest.main()
