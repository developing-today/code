#!/usr/bin/env python3
"""Test the registered mcpx Rust-pilot workload and decision oracle."""

import importlib.util
import json
from pathlib import Path
import unittest


REPLAY_PATH = Path(__file__).resolve().parents[1] / "replay.py"
SPEC = importlib.util.spec_from_file_location("mcpx_pilot_replay", REPLAY_PATH)
REPLAY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(REPLAY)
WORKLOAD = json.loads(REPLAY.WORKLOAD.read_text())


class PilotReplayContractTest(unittest.TestCase):
    def test_versioned_workload_pins_load_and_request_classes(self):
        self.assertEqual(WORKLOAD["format"], "mcpx-rust-pilot-workload/v1")
        self.assertEqual(WORKLOAD["load_points"], [1, 10, 50])
        self.assertEqual(WORKLOAD["warmup_requests"], 500)
        self.assertEqual(WORKLOAD["measured_requests_per_load_point"], 10_000)
        self.assertIn("tool-fanout", WORKLOAD["request_classes"])
        self.assertIn("tool-policy-denied", WORKLOAD["request_classes"])
        self.assertIn("resource-read", WORKLOAD["request_classes"])
        self.assertIn("prompt-get", WORKLOAD["request_classes"])
        self.assertEqual(WORKLOAD["transport_coverage"]["required"], ["stdio", "http"])
        self.assertEqual(
            WORKLOAD["transport_coverage"]["implemented"], ["stdio", "http"]
        )
        self.assertEqual(REPLAY.missing_required_transports(WORKLOAD), [])
        self.assertEqual(
            REPLAY.missing_acceptance_requirements(WORKLOAD, "debug"),
            ["transport:normal-lane-day-ratio", "rust:optimized-release-build"],
        )
        self.assertEqual(
            REPLAY.missing_acceptance_requirements(WORKLOAD, "release"),
            ["transport:normal-lane-day-ratio"],
        )

    def test_mixed_schedule_is_versioned_and_provisional(self):
        # Oracle: deterministic alternating client transports, NOT a measured lane-day ratio.
        self.assertEqual(
            [REPLAY.transport_for(i) for i in range(6)], ["stdio", "http"] * 3
        )
        self.assertEqual(
            WORKLOAD["transport_coverage"]["ratio_source"], "provisional-unmeasured"
        )

    def test_fixed_stub_golden_answers_match_both_framings(self):
        # Oracle: committed golden envelopes; strings remain application bytes.
        fixture = json.loads(REPLAY_PATH.with_name("stub-contract.json").read_text())
        for case in fixture:
            self.assertEqual(REPLAY.stub_response(case["request"]), case["response"])
            self.assertEqual(
                json.loads(REPLAY.stdio_frame(case["request"])), case["response"]
            )

    def test_mixed_pool_retains_http_control(self):
        # Oracle: identical generated config for Go and Rust, with both upstream transports.
        config = REPLAY.upstream_config(
            {"stub": "http://stub", "alpha": "http://alpha"}
        )
        self.assertIn("url", config["stub"])
        self.assertIn("command", config["beta"])
        self.assertEqual(config["beta"]["args"][-1], "--stdio-stub")

    def test_tool_call_p99_pools_every_tool_class(self):
        latencies = {
            "tool-echo-small": list(range(1, 51)),
            "tool-fanout": list(range(51, 101)),
            "resource-read": [1000],
        }
        self.assertEqual(REPLAY.tool_call_p99(latencies), 99)

    def test_request_corpus_is_deterministic_and_exercises_client_policy(self):
        first = [REPLAY.corpus(index, "full") for index in range(40)]
        second = [REPLAY.corpus(index, "full") for index in range(40)]
        self.assertEqual(first, second)
        kind, request = REPLAY.corpus(7, "full")
        self.assertEqual(kind, "tool-policy-denied")
        self.assertEqual(request["params"]["_meta"][REPLAY.META_KEY], "limited")
        self.assertEqual(
            request["params"]["_meta"][REPLAY.META_PROTOCOL], REPLAY.PROTOCOL
        )
        self.assertEqual(request["params"]["_meta"][REPLAY.META_CAPABILITIES], {})

    def test_canonical_json_sorts_nested_keys(self):
        value = {"z": {"y": 1, "a": 2}, "a": 3}
        self.assertEqual(REPLAY.canonical(value), '{"a":3,"z":{"a":2,"y":1}}')

    def test_response_equivalence_preserves_embedded_text_bytes(self):
        go = {"result": {"content": [{"type": "text", "text": '{"a":1,"b":2}'}]}}
        same_with_object_key_reordering = {
            "result": {"content": [{"text": '{"a":1,"b":2}', "type": "text"}]}
        }
        different_embedded_text = {
            "result": {"content": [{"type": "text", "text": '{"b":2,"a":1}'}]}
        }
        self.assertFalse(REPLAY.compare_results(go, same_with_object_key_reordering))
        self.assertTrue(REPLAY.compare_results(go, different_embedded_text))

    def test_measured_window_excludes_setup_and_warmup(self):
        # Oracle: rate uses the union of synchronized measured intervals only.
        results = [
            (10.0, 12.0, {}, [], 0),
            (10.1, 12.2, {}, [], 0),
        ]
        self.assertAlmostEqual(REPLAY.measured_window(results), 2.2)

    def test_pre_registered_threshold_decision(self):
        self.assertEqual(REPLAY.decision_for(2.0, 0.0, 1.25), "adopt")
        self.assertEqual(REPLAY.decision_for(1.0, 0.40, 1.0), "adopt")
        self.assertEqual(REPLAY.decision_for(1.24, 0.14, 1.0), "reject")
        self.assertEqual(REPLAY.decision_for(1.50, 0.20, 1.0), "one-extension")
        self.assertEqual(REPLAY.decision_for(2.0, 0.0, 1.26), "one-extension")

    def test_cli_rejects_unknown_arguments_before_execution(self):
        with self.assertRaises(SystemExit) as raised:
            REPLAY.parse_args(
                ["--go-bin", "/bin/true", "--rust-bin", "/bin/true", "--unknown"]
            )
        self.assertEqual(raised.exception.code, 2)

    def test_source_commit_override_rejects_non_sha_before_execution(self):
        # Oracle: the CLI's full lowercase SHA contract.
        with self.assertRaises(SystemExit) as raised:
            REPLAY.parse_args(
                [
                    "--go-bin",
                    str(REPLAY_PATH),
                    "--rust-bin",
                    str(REPLAY_PATH),
                    "--go-source-commit",
                    "not-a-sha",
                ]
            )
        self.assertEqual(raised.exception.code, 2)

    def test_contract_only_mode_allows_small_request_limits(self):
        executable = str(Path(__file__).resolve())
        args = REPLAY.parse_args(
            [
                "--go-bin",
                executable,
                "--rust-bin",
                executable,
                "--contract-only",
                "--warmup",
                "1",
                "--requests",
                "2",
            ]
        )
        self.assertTrue(args.contract_only)
        self.assertEqual(args.requests, 2)


if __name__ == "__main__":
    unittest.main()
