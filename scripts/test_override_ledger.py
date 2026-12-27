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


if __name__ == "__main__":
    unittest.main()
