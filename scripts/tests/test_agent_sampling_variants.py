import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from agent_sampling_variants import (
    SamplingError,
    build_variants,
    check_v1_unchanged,
    cli_config_plan,
    load_test_gate,
    variant_name,
)


class T(unittest.TestCase):
    def test_four_agents_select_their_variants(self):
        built = build_variants()
        self.assertEqual(
            built["agent_variant"],
            {
                "classifier": "temp-0-cap-256",
                "classifier-complex": "temp-0-cap-512",
                "reasoner": "temp-0",
                "coder": "temp-0p2",
            },
        )

    def test_variants_carry_temp_and_caps_on_route_models(self):
        v = build_variants()["variants"]["temp-0-cap-512"]
        self.assertEqual((v["temperature"], v["maxTokens"]), (0.0, 512))
        self.assertEqual(v["models"], ["scout", "workhorse", "specialist"])

    def test_identical_profiles_dedupe_to_one_variant(self):
        built = build_variants(
            agents={
                "a": {"temperature": 0, "max_tokens": None},
                "b": {"temperature": 0.0, "max_tokens": None},
            }
        )
        self.assertEqual(list(built["variants"]), ["temp-0"])

    def test_bad_sampling_refused(self):
        with self.assertRaises(SamplingError):
            variant_name({"temperature": 3, "max_tokens": None})
        with self.assertRaises(SamplingError):
            variant_name({"temperature": 0, "max_tokens": 0})
        with self.assertRaises(SamplingError):
            build_variants(models=("nope",))

    def test_v1_unchanged_gate(self):
        cfg = {"agent": {"coder": {"temperature": 0.2}}}
        self.assertTrue(check_v1_unchanged(cfg, dict(cfg))["v1_unchanged"])
        with self.assertRaises(SamplingError):
            check_v1_unchanged(cfg, {"agent": {}})

    def test_cli_json_global_for_v2_hosts_only(self):
        plan = cli_config_plan(
            [{"name": "a", "v2_client": True}, {"name": "b", "v2_client": False}],
            {"theme": "t", "diffs": {}, "session": {}},
        )
        self.assertEqual([p["install_global_cli_json"] for p in plan], [True, False])
        with self.assertRaises(SamplingError):
            cli_config_plan([], {"theme": "t"})

    def test_load_test_gate_pass_and_mismatch(self):
        ok = {"classifier": 0, "classifier-complex": 0, "reasoner": 0, "coder": 0.2}
        self.assertTrue(load_test_gate(ok)["pass"])
        bad = dict(ok, coder=1.0)
        out = load_test_gate(bad)
        self.assertFalse(out["pass"])
        self.assertIn("coder", out["findings"][0])

    def test_load_test_missing_agent_is_failure(self):
        out = load_test_gate({"classifier": 0})
        self.assertFalse(out["pass"])
        self.assertEqual(len(out["findings"]), 3)


if __name__ == "__main__":
    unittest.main()
