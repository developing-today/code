import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import float_determinism_guard as guard


class FloatDeterminismGuardTest(unittest.TestCase):
    def plan(self):
        return copy.deepcopy(guard.GOOD_PLAN)

    def test_good_plan_clean(self):
        self.assertEqual(guard.evaluate(self.plan()), [])

    def test_operator_inventory_required(self):
        p = self.plan()
        p["reachable_wasm_operators_inventoried"] = False
        self.assertTrue(any("inventoried" in f for f in guard.evaluate(p)))

    def test_wasmtime_config_inspected(self):
        p = self.plan()
        p["wasmtime_config_inspected_at_pin"] = False
        self.assertTrue(any("Wasmtime" in f for f in guard.evaluate(p)))

    def test_nan_signed_zero_simd_declared(self):
        p = self.plan()
        p["nan_canonicalization_declared"] = False
        p["signed_zero_policy_declared"] = False
        p["simd_policy_declared"] = False
        self.assertEqual(len(guard.evaluate(p)), 3)

    def test_integer_constraint_waives_float_policy(self):
        p = self.plan()
        p["authoritative_payloads_integer_or_fixed_point"] = True
        p["nan_canonicalization_declared"] = False
        p["signed_zero_policy_declared"] = False
        p["simd_policy_declared"] = False
        self.assertEqual(guard.evaluate(p), [])

    def test_host_behavior_not_assumed(self):
        p = self.plan()
        p["host_float_behavior_assumed"] = True
        self.assertTrue(any("host" in f for f in guard.evaluate(p)))

    def test_byte_equality_fixtures_required(self):
        p = self.plan()
        p["cross_arch_byte_equality_fixtures"] = False
        self.assertTrue(any("byte-equality" in f for f in guard.evaluate(p)))

    def test_no_replay_claim_without_fixtures(self):
        p = self.plan()
        p["replay_claim_without_fixtures"] = True
        self.assertTrue(any("replay" in f for f in guard.evaluate(p)))


if __name__ == "__main__":
    unittest.main()
