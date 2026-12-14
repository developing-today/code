#!/usr/bin/env python3
"""Tests for the Home Manager apply wrapper in override_ledger.py (#18342).

Oracle: a validated record is present before the Home Manager switch can
apply it; invalid input prevents the switch, and a failed or interrupted
switch leaves the record in place so a rebuild cannot silently revert a
possibly applied fix.
Run with: python3 -I scripts/test_override_apply.py
"""

import contextlib
import importlib.util
import json
import pathlib
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

HERE = pathlib.Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location(
    "override_ledger", HERE / "override_ledger.py"
)
ledger = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(ledger)


def valid_record() -> dict:
    return {
        "changed": {"kind": "unit", "name": "fleet-queue-broker.service"},
        "host": "amd-6",
        "user": "user",
        "path": "/home/user/.config/systemd/user/fleet-queue-broker.service",
        "reason": "broker crash-looped on a bad unit directive; live fix",
        "issue": "#18342",
        "timestamp": "2026-12-10T23:00:00Z",
        "probe": {
            "kind": "version",
            "target": "systemctl --user show fleet-queue-broker -p ActiveState",
            "expected": "active",
        },
    }


class HomeManagerApplyTests(unittest.TestCase):
    def setUp(self):
        # These record/HM ordering tests isolate the lock. The real descriptor
        # protocol and cross-process exclusion live in test_override_lock.py.
        patcher = patch.object(
            ledger, "activation_lock", side_effect=contextlib.nullcontext
        )
        patcher.start()
        self.addCleanup(patcher.stop)

    def write_record(self, root: pathlib.Path, record: dict) -> pathlib.Path:
        path = root / "record.json"
        path.write_text(json.dumps(record))
        return path

    def test_apply_records_before_home_manager_switch(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            ledger_dir = root / "overrides"
            record_path = self.write_record(root, valid_record())
            expected_command = [
                "/nix/store/home-manager/bin/home-manager",
                "switch",
                "--flake",
                ".#user",
            ]

            def run(command, check=False):
                self.assertEqual(command, expected_command)
                self.assertEqual(len(ledger.load_ledger(ledger_dir)), 1)
                return subprocess.CompletedProcess(command, 0)

            with (
                patch.object(shutil, "which", return_value=expected_command[0]),
                patch.object(subprocess, "run", side_effect=run),
            ):
                result = ledger.main(
                    [
                        "apply",
                        "--ledger-dir",
                        str(ledger_dir),
                        "--record",
                        str(record_path),
                        "--",
                        "switch",
                        "--flake",
                        ".#user",
                    ]
                )

            self.assertEqual(result, 0)
            self.assertEqual(ledger.load_ledger(ledger_dir)[0]["issue"], "#18342")

    def test_invalid_record_prevents_home_manager_switch(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            ledger_dir = root / "overrides"
            record = valid_record()
            del record["probe"]
            record_path = self.write_record(root, record)
            with (
                patch.object(shutil, "which", return_value="/bin/home-manager"),
                patch.object(subprocess, "run") as run,
            ):
                result = ledger.main(
                    [
                        "apply",
                        "--ledger-dir",
                        str(ledger_dir),
                        "--record",
                        str(record_path),
                        "--",
                        "switch",
                    ]
                )
            self.assertEqual(result, 1)
            run.assert_not_called()
            self.assertFalse(ledger_dir.exists())

    def test_failed_switch_keeps_record_and_returns_switch_status(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            ledger_dir = root / "overrides"
            record_path = self.write_record(root, valid_record())
            command = ["/bin/home-manager", "switch", "--flake", ".#user"]
            with (
                patch.object(shutil, "which", return_value=command[0]),
                patch.object(
                    subprocess,
                    "run",
                    return_value=subprocess.CompletedProcess(command, 7),
                ),
            ):
                result = ledger.main(
                    [
                        "apply",
                        "--ledger-dir",
                        str(ledger_dir),
                        "--record",
                        str(record_path),
                        "--",
                        "switch",
                        "--flake",
                        ".#user",
                    ]
                )

            self.assertEqual(result, 7)
            self.assertEqual(len(ledger.load_ledger(ledger_dir)), 1)

    def test_apply_rejects_non_switch_command_before_writing(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            ledger_dir = root / "overrides"
            record_path = self.write_record(root, valid_record())
            with (
                patch.object(shutil, "which", return_value="/bin/home-manager"),
                patch.object(subprocess, "run") as run,
            ):
                with self.assertRaises(SystemExit) as raised:
                    ledger.main(
                        [
                            "apply",
                            "--ledger-dir",
                            str(ledger_dir),
                            "--record",
                            str(record_path),
                            "--",
                            "build",
                        ]
                    )
            self.assertEqual(raised.exception.code, 2)
            run.assert_not_called()
            self.assertFalse(ledger_dir.exists())


if __name__ == "__main__":
    unittest.main()
