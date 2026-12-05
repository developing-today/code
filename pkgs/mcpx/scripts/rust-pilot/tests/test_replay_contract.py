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

    def test_request_corpus_is_deterministic_and_exercises_client_policy(self):
        first = [REPLAY.corpus(index, "full") for index in range(40)]
        second = [REPLAY.corpus(index, "full") for index in range(40)]
        self.assertEqual(first, second)
        kind, request = REPLAY.corpus(7, "full")
        self.assertEqual(kind, "tool-policy-denied")
        self.assertEqual(request["params"]["_meta"][REPLAY.META_KEY], "limited")
        self.assertEqual(request["params"]["_meta"][REPLAY.META_PROTOCOL], REPLAY.PROTOCOL)
        self.assertEqual(request["params"]["_meta"][REPLAY.META_CAPABILITIES], {})

    def test_canonical_json_sorts_nested_keys(self):
        value = {"z": {"y": 1, "a": 2}, "a": 3}
        self.assertEqual(REPLAY.canonical(value), '{"a":3,"z":{"a":2,"y":1}}')

    def test_pre_registered_threshold_decision(self):
        self.assertEqual(REPLAY.decision_for(2.0, 0.0, 1.25), "adopt")
        self.assertEqual(REPLAY.decision_for(1.0, 0.40, 1.0), "adopt")
        self.assertEqual(REPLAY.decision_for(1.24, 0.14, 1.0), "reject")
        self.assertEqual(REPLAY.decision_for(1.50, 0.20, 1.0), "one-extension")
        self.assertEqual(REPLAY.decision_for(2.0, 0.0, 1.26), "one-extension")

    def test_cli_rejects_unknown_arguments_before_execution(self):
        with self.assertRaises(SystemExit) as raised:
            REPLAY.parse_args(["--go-bin", "/bin/true", "--rust-bin", "/bin/true", "--unknown"])
        self.assertEqual(raised.exception.code, 2)

    def test_source_commit_override_rejects_non_sha_before_execution(self):
        # Oracle: the CLI's full lowercase SHA contract.
        with self.assertRaises(SystemExit) as raised:
            REPLAY.parse_args([
                "--go-bin", str(REPLAY_PATH), "--rust-bin", str(REPLAY_PATH),
                "--go-source-commit", "not-a-sha",
            ])
        self.assertEqual(raised.exception.code, 2)

    def test_contract_only_mode_allows_small_request_limits(self):
        executable = str(Path(__file__).resolve())
        args = REPLAY.parse_args([
            "--go-bin", executable, "--rust-bin", executable,
            "--contract-only", "--warmup", "1", "--requests", "2",
        ])
        self.assertTrue(args.contract_only)
        self.assertEqual(args.requests, 2)


if __name__ == "__main__":
    unittest.main()
