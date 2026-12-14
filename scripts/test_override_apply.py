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
import os
import pathlib
import pwd
import shutil
from types import SimpleNamespace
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
        "host": os.uname().nodename,
        "user": pwd.getpwuid(os.geteuid()).pw_name,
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
        # Trusted identity is fixed, independent of the runner and USER/LOGNAME.
        for identity in (
            patch.object(os, "uname", return_value=SimpleNamespace(nodename="amd-6")),
            patch.object(os, "geteuid", return_value=4242),
            patch.object(pwd, "getpwuid", return_value=SimpleNamespace(pw_name="user")),
        ):
            identity.start()
            self.addCleanup(identity.stop)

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

    def test_foreign_scope_prevents_publication_and_switch(self):
        """Oracle: neither side effect is allowed for any mismatched scope."""
        for host, user in (
            ("other-host", "user"),
            ("amd-6", "other-user"),
            ("other-host", "other-user"),
        ):
            with (
                self.subTest(host=host, user=user),
                tempfile.TemporaryDirectory() as tmp,
            ):
                directory = pathlib.Path(tmp) / "overrides"
                record = valid_record()
                record.update(host=host, user=user)
                with (
                    patch.object(shutil, "which", return_value="/bin/home-manager"),
                    patch.object(subprocess, "run") as run,
                    patch.object(
                        ledger, "append_record", wraps=ledger.append_record
                    ) as publish,
                    patch.dict(
                        os.environ, {"USER": user, "LOGNAME": user, "HOSTNAME": host}
                    ),
                ):
                    with self.assertRaisesRegex(ledger.LedgerError, "local.*scope"):
                        ledger.apply_with_home_manager(directory, record, ["switch"])
                publish.assert_not_called()
                run.assert_not_called()
                self.assertFalse(directory.exists())

    def test_scope_mismatch_precedes_ledger_load(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = pathlib.Path(tmp) / "overrides"
            record = valid_record()
            record["host"] = "other-host"
            with (
                patch.object(ledger, "load_ledger") as load,
                patch.object(ledger, "append_record") as publish,
                patch.object(ledger.shutil, "which", return_value="/bin/home-manager"),
                patch.object(ledger.subprocess, "run") as run,
            ):
                with self.assertRaisesRegex(ledger.LedgerError, "local.*scope"):
                    ledger.apply_with_home_manager(directory, record, ["switch"])
            load.assert_not_called()
            publish.assert_not_called()
            run.assert_not_called()

    def test_identity_lookup_failures_fail_closed_before_side_effects(self):
        for failure in (OSError("uname unavailable"), KeyError(4242)):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as tmp:
                directory = pathlib.Path(tmp) / "overrides"
                with (
                    patch.object(os, "uname", side_effect=failure)
                    if isinstance(failure, OSError)
                    else patch.object(
                        os, "uname", return_value=SimpleNamespace(nodename="amd-6")
                    ),
                    patch.object(pwd, "getpwuid", side_effect=failure),
                    patch.object(ledger, "append_record") as publish,
                    patch.object(ledger.subprocess, "run") as run,
                ):
                    with self.assertRaisesRegex(
                        ledger.LedgerError, "trusted local scope"
                    ):
                        ledger.apply_with_home_manager(
                            directory, valid_record(), ["switch"]
                        )
                publish.assert_not_called()
                run.assert_not_called()
                self.assertFalse(directory.exists())

    def test_cli_wrong_scope_cannot_run_home_manager(self):
        """Oracle: CLI exits 1 before publication or even mocked HM execution."""
        for field, value in (("host", "other-host"), ("user", "other-user")):
            with self.subTest(field=field), tempfile.TemporaryDirectory() as tmp:
                root = pathlib.Path(tmp)
                directory = root / "overrides"
                record = valid_record()
                record[field] = value
                record_path = self.write_record(root, record)
                with (
                    patch.object(shutil, "which", return_value="/bin/home-manager"),
                    patch.object(
                        subprocess,
                        "run",
                        return_value=subprocess.CompletedProcess([], 0),
                    ) as run,
                ):
                    result = ledger.main(
                        [
                            "apply",
                            "--ledger-dir",
                            str(directory),
                            "--record",
                            str(record_path),
                            "--",
                            "switch",
                        ]
                    )
                self.assertEqual(result, 1)
                run.assert_not_called()
                self.assertFalse(directory.exists())

    def test_matching_scope_uses_effective_identity_not_environment(self):
        """Oracle: effective uid lookup, not spoofed login environment, permits apply."""
        with tempfile.TemporaryDirectory() as tmp:
            directory = pathlib.Path(tmp) / "overrides"
            record = valid_record()
            with (
                patch.dict(
                    os.environ,
                    {"USER": "impostor", "LOGNAME": "impostor", "HOSTNAME": "impostor"},
                ),
                patch.object(shutil, "which", return_value="/bin/home-manager"),
                patch.object(
                    subprocess, "run", return_value=subprocess.CompletedProcess([], 0)
                ),
                patch.object(
                    pwd, "getpwuid", return_value=SimpleNamespace(pw_name="user")
                ) as lookup,
            ):
                _, status = ledger.apply_with_home_manager(
                    directory, record, ["switch"]
                )
            self.assertEqual(status, 0)
            lookup.assert_called_once_with(4242)
            self.assertEqual(ledger.load_ledger(directory), [record])

    def test_foreign_record_still_supported_by_generic_ledger(self):
        """Oracle: generic record/load remain scope-neutral."""
        with tempfile.TemporaryDirectory() as tmp:
            directory = pathlib.Path(tmp) / "overrides"
            record = valid_record()
            record.update(host="other-host", user="other-user")
            ledger.append_record(directory, record)
            self.assertEqual(ledger.load_ledger(directory), [record])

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
