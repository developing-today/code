#!/usr/bin/env python3
"""Tests for scripts/override_preswitch.py (#18342 slice 2).

Oracle: design of record section 3.2 + #18342 acceptance criteria —
a pre-switch check detects a candidate that would remove an open
override and prevents the switch unless the change is represented in
the candidate (absorbed) or the override is reapplied; a held switch
reports the affected override and why; an override still open after
three rebuild cycles is surfaced for attention.

Run:
  python3 -I -m unittest scripts.test_override_preswitch -v
or:
  python3 -I scripts/test_override_preswitch.py
"""

import importlib.util
import json
import pathlib
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location(
    "override_preswitch", HERE / "override_preswitch.py"
)
gate = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(gate)
ledger = gate.ledger


def valid_record(**overrides) -> dict:
    record = {
        "changed": {"kind": "unit", "name": "fleet-queue-broker.service"},
        "host": "amd-6",
        "user": "user",
        "path": "/home/user/.config/systemd/user/fleet-queue-broker.service",
        "reason": "broker crash-looped on a bad unit directive; live fix",
        "issue": "#18342",
        "timestamp": "2026-12-03T06:54:00Z",
        "probe": {
            "kind": "version",
            "target": "systemctl --user show fleet-queue-broker -p ActiveState",
            "expected": "active",
        },
    }
    record.update(overrides)
    return record


def expressed_for(record: dict, probe=None) -> dict:
    return {
        "changed": dict(record["changed"]),
        "path": record["path"],
        "probe": dict(probe if probe is not None else record["probe"]),
    }


def manifest(*expressed, host="amd-6", user="user") -> dict:
    return {"host": host, "user": user, "expressed": list(expressed)}


class PreswitchDecisionTests(unittest.TestCase):
    def test_absorbed_override_allows_switch(self):
        record = valid_record()
        report = gate.decide([record], manifest(expressed_for(record)), set())
        self.assertTrue(report["switch_allowed"])
        self.assertEqual(report["holds"], 0)
        self.assertEqual(report["decisions"][0]["decision"], "absorbed")
        self.assertFalse(report["decisions"][0]["escalated"])

    def test_reapplied_override_allows_switch(self):
        record = valid_record()
        key = ("unit", "fleet-queue-broker.service", record["path"])
        report = gate.decide([record], manifest(), {key})
        self.assertTrue(report["switch_allowed"])
        self.assertEqual(report["decisions"][0]["decision"], "reapply")

    def test_held_revert_blocks_switch_and_reports_why(self):
        record = valid_record()
        report = gate.decide([record], manifest(), set())
        self.assertFalse(report["switch_allowed"])
        self.assertEqual(report["holds"], 1)
        decision = report["decisions"][0]
        self.assertEqual(decision["decision"], "hold")
        self.assertIn("would remove the live fix", decision["reason"])
        self.assertEqual(decision["changed"]["name"], "fleet-queue-broker.service")

    def test_held_divergence_blocks_switch(self):
        record = valid_record()
        diverged = dict(record["probe"], expected="activating")
        report = gate.decide(
            [record], manifest(expressed_for(record, probe=diverged)), set()
        )
        self.assertFalse(report["switch_allowed"])
        decision = report["decisions"][0]
        self.assertEqual(decision["decision"], "hold")
        self.assertIn("diverge", decision["reason"])

    def test_escalation_after_three_cycles(self):
        record = valid_record(cycles_open=3)
        report = gate.decide([record], manifest(), set())
        decision = report["decisions"][0]
        self.assertEqual(decision["decision"], "hold")
        self.assertTrue(decision["escalated"])
        self.assertEqual(report["escalations"], [decision])

    def test_absorbed_override_is_not_escalated(self):
        record = valid_record(cycles_open=5)
        report = gate.decide([record], manifest(expressed_for(record)), set())
        self.assertEqual(report["decisions"][0]["decision"], "absorbed")
        self.assertFalse(report["decisions"][0]["escalated"])
        self.assertEqual(report["escalations"], [])

    def test_closed_entry_is_not_decided(self):
        record = valid_record(status="closed", closed_reason="absorbed by flake")
        report = gate.decide([record], manifest(), set())
        self.assertEqual(report["decisions"], [])
        self.assertTrue(report["switch_allowed"])

    def test_out_of_scope_host_is_not_a_hold(self):
        record = valid_record(host="other-host")
        report = gate.decide([record], manifest(), set())
        self.assertEqual(report["decisions"][0]["decision"], "out-of-scope")
        self.assertTrue(report["switch_allowed"])

    def test_malformed_manifest_fails_closed(self):
        with self.assertRaises(gate.GateError):
            gate.decide([valid_record()], {"host": "amd-6"}, set())
        with self.assertRaises(gate.GateError):
            gate.decide(
                [valid_record()],
                manifest(
                    {
                        "changed": {"kind": "bogus", "name": "x"},
                        "path": "/p",
                        "probe": {"kind": "version", "target": "t", "expected": "e"},
                    }
                ),
                set(),
            )

    def test_cli_exit_codes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            ledger_dir = root / "overrides"
            ledger.append_record(ledger_dir, valid_record())
            manifest_path = root / "manifest.json"
            manifest_path.write_text(json.dumps(manifest()))
            # Candidate expresses nothing, no plan: hold -> exit 3.
            self.assertEqual(
                gate.main(
                    [
                        "check",
                        "--ledger-dir",
                        str(ledger_dir),
                        "--manifest",
                        str(manifest_path),
                    ]
                ),
                3,
            )
            # Absorbed candidate: exit 0.
            manifest_path.write_text(
                json.dumps(manifest(expressed_for(valid_record())))
            )
            self.assertEqual(
                gate.main(
                    [
                        "check",
                        "--ledger-dir",
                        str(ledger_dir),
                        "--manifest",
                        str(manifest_path),
                    ]
                ),
                0,
            )
            # Malformed manifest: exit 1, fail closed.
            manifest_path.write_text("{not json")
            self.assertEqual(
                gate.main(
                    [
                        "check",
                        "--ledger-dir",
                        str(ledger_dir),
                        "--manifest",
                        str(manifest_path),
                    ]
                ),
                1,
            )


if __name__ == "__main__":
    unittest.main()
