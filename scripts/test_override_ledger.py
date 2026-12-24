#!/usr/bin/env python3
"""Tests for scripts/override_ledger.py (#18342 slice 1).

Oracle: design of record section 3.2 — an override record states what
changed (unit/package/config), where (host, user, path), why, the issue,
when, and a live probe; malformed or unverifiable entries fail closed.
Run:
  python3 -I -m unittest scripts.test_override_ledger -v
or:
  python3 -I scripts/test_override_ledger.py
"""

import importlib.util
import json
import pathlib
import tempfile
import unittest
from unittest import mock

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
        "timestamp": "2026-12-03T06:54:00Z",
        "probe": {
            "kind": "version",
            "target": "systemctl --user show fleet-queue-broker -p ActiveState",
            "expected": "active",
        },
    }


class RecordCreationTests(unittest.TestCase):
    def test_record_creation_writes_one_entry_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            ledger_dir = pathlib.Path(tmp) / "overrides"
            written = ledger.append_record(ledger_dir, valid_record())
            self.assertTrue(written.is_file())
            self.assertEqual(written.parent, ledger_dir)
            loaded = ledger.load_ledger(ledger_dir)
            self.assertEqual(len(loaded), 1)
            self.assertEqual(loaded[0]["changed"]["name"], "fleet-queue-broker.service")
            self.assertEqual(loaded[0]["issue"], "#18342")

    def test_record_creation_refuses_duplicate_entry(self):
        with tempfile.TemporaryDirectory() as tmp:
            ledger_dir = pathlib.Path(tmp) / "overrides"
            ledger.append_record(ledger_dir, valid_record())
            with self.assertRaises(ledger.LedgerError):
                ledger.append_record(ledger_dir, valid_record())

    def test_issue_url_form_accepted(self):
        record = valid_record()
        record["issue"] = "https://github.com/developing-today/code/issues/18342"
        self.assertIs(ledger.validate_record(record), record)


class FailClosedValidationTests(unittest.TestCase):
    def assert_rejected(self, mutate):
        record = valid_record()
        mutate(record)
        with self.assertRaises(ledger.LedgerError):
            ledger.validate_record(record)

    def test_missing_required_field_rejected(self):
        self.assert_rejected(lambda r: r.pop("reason"))

    def test_unknown_field_rejected(self):
        self.assert_rejected(lambda r: r.update({"surprise": True}))

    def test_unknown_changed_kind_rejected(self):
        self.assert_rejected(lambda r: r["changed"].update({"kind": "file"}))

    def test_unverifiable_probe_rejected(self):
        self.assert_rejected(lambda r: r["probe"].update({"expected": "  "}))
        self.assert_rejected(lambda r: r["probe"].update({"kind": "vibes"}))

    def test_bad_issue_reference_rejected(self):
        self.assert_rejected(lambda r: r.update({"issue": "somewhere on a wiki"}))

    def test_naive_timestamp_rejected(self):
        self.assert_rejected(lambda r: r.update({"timestamp": "2026-12-03 06:54"}))

    def test_load_fails_closed_on_malformed_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            ledger_dir = pathlib.Path(tmp) / "overrides"
            ledger.append_record(ledger_dir, valid_record())
            (ledger_dir / "broken.json").write_text("{not json")
            with self.assertRaises(ledger.LedgerError):
                ledger.load_ledger(ledger_dir)

    def test_load_fails_closed_on_invalid_entry(self):
        with tempfile.TemporaryDirectory() as tmp:
            ledger_dir = pathlib.Path(tmp) / "overrides"
            ledger_dir.mkdir()
            bad = valid_record()
            del bad["probe"]
            (ledger_dir / "entry.json").write_text(json.dumps(bad))
            with self.assertRaises(ledger.LedgerError):
                ledger.load_ledger(ledger_dir)


class ConservativeGuardTests(unittest.TestCase):
    """Oracle: validate all entries; hold iff an open local entry exists."""

    def test_scope_status_matrix(self):
        for host in ("amd-6", "other"):
            for user in ("user", "other"):
                for status in (None, "open", "closed"):
                    with self.subTest(host=host, user=user, status=status):
                        with tempfile.TemporaryDirectory() as tmp:
                            record = valid_record()
                            record.update(host=host, user=user)
                            if status is not None:
                                record["status"] = status
                            ledger.append_record(pathlib.Path(tmp), record)
                            if (
                                host == "amd-6"
                                and user == "user"
                                and status != "closed"
                            ):
                                with self.assertRaisesRegex(
                                    ledger.LedgerError, "#18342"
                                ):
                                    ledger.conservative_guard(
                                        pathlib.Path(tmp), "amd-6", "user"
                                    )
                            else:
                                ledger.conservative_guard(
                                    pathlib.Path(tmp), "amd-6", "user"
                                )

    def test_empty_existing_ledger_allows_missing_holds(self):
        with tempfile.TemporaryDirectory() as tmp:
            ledger.conservative_guard(pathlib.Path(tmp), "amd-6", "user")
            with self.assertRaises(ledger.LedgerError):
                ledger.conservative_guard(
                    pathlib.Path(tmp) / "missing", "amd-6", "user"
                )

    def test_malformed_foreign_record_still_holds(self):
        with tempfile.TemporaryDirectory() as tmp:
            (pathlib.Path(tmp) / "foreign.json").write_text('{"host":"other"}')
            with self.assertRaises(ledger.LedgerError):
                ledger.conservative_guard(pathlib.Path(tmp), "amd-6", "user")

    def test_unreadable_scan_and_invalid_encoding_hold(self):
        with tempfile.TemporaryDirectory() as tmp:
            with mock.patch.object(
                pathlib.Path, "iterdir", side_effect=PermissionError("denied")
            ):
                with self.assertRaises(ledger.LedgerError):
                    ledger.conservative_guard(pathlib.Path(tmp), "amd-6", "user")
            (pathlib.Path(tmp) / "bad.json").write_bytes(b"\xff")
            with self.assertRaises(ledger.LedgerError):
                ledger.conservative_guard(pathlib.Path(tmp), "amd-6", "user")

    def test_cli_refuses_root_and_nonroot_does_not_execute_probes(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = ["guard", "--ledger-dir", tmp, "--host", "amd-6", "--user", "user"]
            with mock.patch.object(ledger.os, "geteuid", return_value=0):
                self.assertEqual(ledger.main(args), 1)
            record = valid_record()
            ledger.append_record(pathlib.Path(tmp), record)
            before = {p.name: p.read_bytes() for p in pathlib.Path(tmp).iterdir()}
            with (
                mock.patch.object(ledger.os, "geteuid", return_value=1000),
                mock.patch.object(ledger.subprocess, "run") as run,
            ):
                self.assertEqual(ledger.main(args), 1)
                run.assert_not_called()
            self.assertEqual(
                before, {p.name: p.read_bytes() for p in pathlib.Path(tmp).iterdir()}
            )

    def test_closed_record_cannot_apply(self):
        with tempfile.TemporaryDirectory() as tmp:
            record = valid_record()
            record["status"] = "closed"
            with mock.patch.object(ledger.subprocess, "run") as run:
                with self.assertRaises(ledger.LedgerError):
                    ledger.apply_with_home_manager(
                        pathlib.Path(tmp), record, ["switch"]
                    )
                run.assert_not_called()
            self.assertEqual(list(pathlib.Path(tmp).iterdir()), [])

    def test_filename_cannot_escape_ledger(self):
        record = valid_record()
        record["host"] = "../../escape"
        with self.assertRaises(ledger.LedgerError):
            ledger.validate_record(record)
        record = valid_record()
        record["timestamp"] = "2026-12-03/06:54:00+00:00"
        ledger.validate_record(record)
        self.assertNotIn("/", ledger.entry_filename(record))

    def test_unreadable_entry_and_non_directory_hold(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp)
            (path / "entry.json").write_text("{}")
            with mock.patch.object(
                pathlib.Path, "read_text", side_effect=PermissionError("denied")
            ):
                with self.assertRaises(ledger.LedgerError):
                    ledger.conservative_guard(path, "amd-6", "user")
            with self.assertRaises(ledger.LedgerError):
                ledger.conservative_guard(path / "entry.json", "amd-6", "user")

    def test_production_wiring_uses_store_code_and_unprivileged_fixed_scope(self):
        # Oracle: trust-boundary wiring contract, not a Nix evaluation test.
        source = (HERE.parent / "nixos/hosts/amd-agent-rebuild.nix").read_text()
        for fragment in (
            'pkgs.writeText "override_ledger.py"',
            "builtins.readFile ../../scripts/override_ledger.py",
            'liveOverrideLedger = "/home/user/.local/state/fleet/overrides"',
            "${pkgs.util-linux}/bin/runuser -u user --",
            "${pkgs.python3}/bin/python3 -I ${overrideLedger} guard",
            "--ledger-dir ${liveOverrideLedger}",
            "config.networking.hostName",
        ):
            self.assertIn(fragment, source)

    def test_default_is_fixed_persistent_path(self):
        self.assertEqual(
            str(ledger.DEFAULT_LEDGER_DIR), "/home/user/.local/state/fleet/overrides"
        )


if __name__ == "__main__":
    unittest.main()
