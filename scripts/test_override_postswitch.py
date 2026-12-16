#!/usr/bin/env python3
"""Tests for scripts/override_postswitch.py (#18342 slice 3).

Oracle: #18342 acceptance criteria 4 (post-switch probes verify
rectification; a successful probe closes the entry) and 5 (an override
still open after three rebuild cycles is surfaced). Every test names
the criterion behaviour it pins. Run: python3 -m unittest
test_override_postswitch -v  (from scripts/, or anywhere — the module
under test is loaded by path).
"""

from __future__ import annotations

import importlib.util
import json
import pathlib
import sys
import tempfile
import unittest

_HERE = pathlib.Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location(
    "override_postswitch", _HERE / "override_postswitch.py"
)
post = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(post)
ledger = post.ledger


def make_record(**overrides):
    record = {
        "changed": {"kind": "unit", "name": "power-guard.service"},
        "host": "amd-6",
        "user": "user",
        "path": "/home/user/.config/systemd/user/power-guard.service",
        "reason": "hold the live fix until the flake expresses it",
        "issue": "#18342",
        "timestamp": "2026-12-02T09:00:00+00:00",
        "probe": {
            "kind": "version",
            "target": "power-guard --version",
            "expected": "1.2.0",
        },
    }
    record.update(overrides)
    return record


def make_result(record, outcome="pass", observed="1.2.0", probe=None):
    return {
        "changed": {
            "kind": record["changed"]["kind"],
            "name": record["changed"]["name"],
        },
        "path": record["path"],
        "probe": probe if probe is not None else dict(record["probe"]),
        "outcome": outcome,
        "observed": observed,
        "rectification": "absorbed",
    }


def make_manifest(results, **overrides):
    manifest = {
        "host": "amd-6",
        "user": "user",
        "generation": "nixos-system-amd-42",
        "results": results,
    }
    manifest.update(overrides)
    return manifest


class DecideTests(unittest.TestCase):
    def test_successful_probe_closes_entry(self):
        record = make_record()
        report = post.decide([record], make_manifest([make_result(record)]))
        self.assertEqual(report["closed"], 1)
        self.assertEqual(report["kept_open"], 0)
        self.assertTrue(report["all_verified"])
        decision = report["decisions"][0]
        self.assertEqual(decision["decision"], "close")
        self.assertIn("nixos-system-amd-42", decision["reason"])

    def test_reapplied_override_stays_open_after_passing_probe(self):
        """Oracle: a passing probe does not prove the flake absorbed a reapply."""
        record = make_record()
        result = make_result(record)
        result["rectification"] = "reapplied"
        report = post.decide([record], make_manifest([result]))
        decision = report["decisions"][0]
        self.assertEqual(decision["decision"], "keep-open")
        self.assertEqual(decision["new_cycles_open"], 1)
        self.assertIn("reapplied", decision["reason"])
        self.assertEqual(report["closed"], 0)

    def test_missing_rectification_provenance_stays_open(self):
        """Oracle: legacy manifests cannot claim absorption by omission."""
        record = make_record()
        result = make_result(record)
        del result["rectification"]
        report = post.decide([record], make_manifest([result]))
        decision = report["decisions"][0]
        self.assertEqual(decision["decision"], "keep-open")
        self.assertIn("no rectification provenance", decision["reason"])
        self.assertEqual(report["closed"], 0)

    def test_failed_probe_keeps_entry_open_and_advances_cycle(self):
        record = make_record()
        report = post.decide(
            [record],
            make_manifest([make_result(record, outcome="fail", observed="1.1.0")]),
        )
        self.assertEqual(report["closed"], 0)
        self.assertEqual(report["kept_open"], 1)
        self.assertFalse(report["all_verified"])
        decision = report["decisions"][0]
        self.assertEqual(decision["decision"], "keep-open")
        self.assertEqual(decision["new_cycles_open"], 1)
        self.assertFalse(decision["escalated"])

    def test_missing_probe_result_keeps_entry_open(self):
        record = make_record()
        report = post.decide([record], make_manifest([]))
        decision = report["decisions"][0]
        self.assertEqual(decision["decision"], "keep-open")
        self.assertIn("no probe result", decision["reason"])
        self.assertEqual(decision["new_cycles_open"], 1)

    def test_escalation_after_three_cycles(self):
        record = make_record(cycles_open=2)
        report = post.decide(
            [record],
            make_manifest([make_result(record, outcome="fail", observed="1.1.0")]),
        )
        decision = report["decisions"][0]
        self.assertEqual(decision["new_cycles_open"], 3)
        self.assertTrue(decision["escalated"])
        self.assertEqual(report["escalations"], [decision])

    def test_no_escalation_before_three_cycles(self):
        record = make_record(cycles_open=1)
        report = post.decide(
            [record],
            make_manifest([make_result(record, outcome="fail", observed="1.1.0")]),
        )
        self.assertFalse(report["decisions"][0]["escalated"])
        self.assertEqual(report["escalations"], [])

    def test_closed_entry_ignored(self):
        record = make_record(status="closed", closed_reason="absorbed earlier")
        report = post.decide([record], make_manifest([]))
        self.assertEqual(report["decisions"], [])
        self.assertTrue(report["all_verified"])

    def test_out_of_scope_entry_untouched(self):
        record = make_record(host="other-host")
        report = post.decide([record], make_manifest([]))
        decision = report["decisions"][0]
        self.assertEqual(decision["decision"], "out-of-scope")
        self.assertNotIn("new_cycles_open", decision)
        self.assertTrue(report["all_verified"])

    def test_probe_mismatch_does_not_close(self):
        record = make_record()
        other_probe = {
            "kind": "version",
            "target": "power-guard --version",
            "expected": "9.9.9",
        }
        report = post.decide(
            [record],
            make_manifest([make_result(record, probe=other_probe, observed="9.9.9")]),
        )
        decision = report["decisions"][0]
        self.assertEqual(decision["decision"], "keep-open")
        self.assertIn("different probe", decision["reason"])

    def test_malformed_manifest_fails_closed(self):
        record = make_record()
        bad = make_manifest([make_result(record)])
        del bad["generation"]
        with self.assertRaises(post.ProbeError):
            post.decide([record], bad)

    def test_contradictory_exact_value_pass_fails_closed(self):
        """Oracle: U4 verification cannot accept evidence contradicting its probe."""
        for kind, expected, observed in (
            ("version", "1.2.0", "1.1.0"),
            ("file-hash", "sha256:abc123", "sha256:def456"),
        ):
            with self.subTest(kind=kind):
                record = make_record(
                    probe={"kind": kind, "target": "live target", "expected": expected}
                )
                with self.assertRaisesRegex(post.ProbeError, "observed.*expected"):
                    post.decide(
                        [record],
                        make_manifest([make_result(record, observed=observed)]),
                    )

    def test_unknown_rectification_provenance_fails_closed(self):
        """Oracle: provenance only accepts the two stated rectification paths."""
        record = make_record()
        result = make_result(record)
        result["rectification"] = "probably-absorbed"
        with self.assertRaisesRegex(post.ProbeError, "rectification"):
            post.decide([record], make_manifest([result]))

    def test_pass_without_observed_fails_closed(self):
        record = make_record()
        result = make_result(record)
        del result["observed"]
        with self.assertRaises(post.ProbeError):
            post.decide([record], make_manifest([result]))


class ExactValueInvariantTests(unittest.TestCase):
    def test_only_matching_pass_can_close_exact_value_probe(self):
        """Oracle: exact string equality AND pass are necessary for closure (U4)."""
        for kind, expected in (("version", "1.2.0"), ("file-hash", "sha256:abc123")):
            for observed in (
                expected,
                "different",
                " " + expected,
                expected + "\n",
                expected.upper(),
            ):
                for outcome in ("pass", "fail"):
                    with self.subTest(kind=kind, observed=observed, outcome=outcome):
                        record = make_record(
                            probe={
                                "kind": kind,
                                "target": "live target",
                                "expected": expected,
                            }
                        )
                        manifest = make_manifest(
                            [make_result(record, outcome=outcome, observed=observed)]
                        )
                        if outcome == "pass" and observed != expected:
                            with self.assertRaises(post.ProbeError):
                                post.decide([record], manifest)
                        else:
                            report = post.decide([record], manifest)
                            self.assertEqual(report["closed"], int(outcome == "pass"))
                            self.assertEqual(
                                report["kept_open"], int(outcome == "fail")
                            )

    def test_behaviour_pass_does_not_require_literal_equality(self):
        """Oracle: behaviour outcomes are producer-defined, not exact-value probes."""
        record = make_record(
            probe={
                "kind": "behaviour",
                "target": "health check",
                "expected": "service healthy",
            }
        )
        report = post.decide(
            [record],
            make_manifest([make_result(record, observed="HTTP 200; checks passed")]),
        )
        self.assertEqual(report["closed"], 1)


class CliTests(unittest.TestCase):
    def _write_ledger(self, tmp, records):
        ledger_dir = pathlib.Path(tmp) / "overrides"
        for record in records:
            ledger.append_record(ledger_dir, record)
        return ledger_dir

    def _write_manifest(self, tmp, manifest):
        path = pathlib.Path(tmp) / "manifest.json"
        path.write_text(json.dumps(manifest))
        return path

    def test_cli_contradictory_pass_never_mutates_any_ledger_entry(self):
        """Oracle: invalid evidence aborts the whole apply, byte-for-byte (U4)."""
        for kind in ("version", "file-hash"):
            with self.subTest(kind=kind), tempfile.TemporaryDirectory() as tmp:
                valid = make_record()
                invalid = make_record(
                    changed={"kind": "config", "name": "settings"},
                    path="/home/user/.config/settings",
                    probe={"kind": kind, "target": "live target", "expected": "wanted"},
                )
                ledger_dir = self._write_ledger(tmp, [valid, invalid])
                before = {p.name: p.read_bytes() for p in ledger_dir.iterdir()}
                manifest_path = self._write_manifest(
                    tmp,
                    make_manifest(
                        [
                            make_result(valid),
                            make_result(invalid, observed="not wanted"),
                        ]
                    ),
                )
                rc = post.main(
                    [
                        "verify",
                        "--ledger-dir",
                        str(ledger_dir),
                        "--manifest",
                        str(manifest_path),
                        "--apply",
                    ]
                )
                self.assertEqual(rc, 1)
                self.assertEqual(
                    {p.name: p.read_bytes() for p in ledger_dir.iterdir()}, before
                )

    def test_cli_matching_exact_value_pass_closes_and_fail_stays_open(self):
        """Oracle: U4 closes only verified passes, never explicit failures."""
        for kind in ("version", "file-hash"):
            for outcome, expected_rc, expected_status in (
                ("pass", 0, "closed"),
                ("fail", 2, "open"),
            ):
                with (
                    self.subTest(kind=kind, outcome=outcome),
                    tempfile.TemporaryDirectory() as tmp,
                ):
                    record = make_record(
                        probe={
                            "kind": kind,
                            "target": "live target",
                            "expected": "wanted",
                        }
                    )
                    ledger_dir = self._write_ledger(tmp, [record])
                    manifest_path = self._write_manifest(
                        tmp,
                        make_manifest(
                            [make_result(record, outcome=outcome, observed="wanted")]
                        ),
                    )
                    rc = post.main(
                        [
                            "verify",
                            "--ledger-dir",
                            str(ledger_dir),
                            "--manifest",
                            str(manifest_path),
                            "--apply",
                        ]
                    )
                    self.assertEqual(rc, expected_rc)
                    updated = ledger.load_ledger(ledger_dir)[0]
                    self.assertEqual(updated.get("status", "open"), expected_status)
                    if outcome == "fail":
                        self.assertEqual(updated["cycles_open"], 1)

    def test_cli_apply_keeps_reapplied_record_open(self):
        """Oracle: apply persists reapply cycle without closing the live override."""
        with tempfile.TemporaryDirectory() as tmp:
            record = make_record()
            ledger_dir = self._write_ledger(tmp, [record])
            result = make_result(record)
            result["rectification"] = "reapplied"
            manifest_path = self._write_manifest(tmp, make_manifest([result]))
            rc = post.main(
                [
                    "verify",
                    "--ledger-dir",
                    str(ledger_dir),
                    "--manifest",
                    str(manifest_path),
                    "--apply",
                ]
            )
            self.assertEqual(rc, 2)
            updated = ledger.load_ledger(ledger_dir)[0]
            self.assertEqual(updated.get("status", "open"), "open")
            self.assertEqual(updated["cycles_open"], 1)

    def test_cli_exit_codes_and_apply_writes_back(self):
        record = make_record()
        other = make_record(
            changed={"kind": "package", "name": "restic"},
            path="/home/user/.nix-profile/bin/restic",
            timestamp="2026-12-02T10:00:00+00:00",
            probe={"kind": "version", "target": "restic version", "expected": "0.17.0"},
        )
        with tempfile.TemporaryDirectory() as tmp:
            ledger_dir = self._write_ledger(tmp, [record, other])
            manifest_path = self._write_manifest(
                tmp,
                make_manifest(
                    [
                        make_result(record),
                        make_result(other, outcome="fail", observed="0.16.0"),
                    ]
                ),
            )
            rc = post.main(
                [
                    "verify",
                    "--ledger-dir",
                    str(ledger_dir),
                    "--manifest",
                    str(manifest_path),
                    "--apply",
                ]
            )
            self.assertEqual(rc, 2)
            entries = {r["changed"]["name"]: r for r in ledger.load_ledger(ledger_dir)}
            self.assertEqual(entries["power-guard.service"]["status"], "closed")
            self.assertIn(
                "probe passed", entries["power-guard.service"]["closed_reason"]
            )
            self.assertEqual(entries["restic"].get("status", "open"), "open")
            self.assertEqual(entries["restic"]["cycles_open"], 1)

    def test_cli_all_verified_exit_zero(self):
        record = make_record()
        with tempfile.TemporaryDirectory() as tmp:
            ledger_dir = self._write_ledger(tmp, [record])
            manifest_path = self._write_manifest(
                tmp, make_manifest([make_result(record)])
            )
            rc = post.main(
                [
                    "verify",
                    "--ledger-dir",
                    str(ledger_dir),
                    "--manifest",
                    str(manifest_path),
                ]
            )
            self.assertEqual(rc, 0)
            # No --apply: the ledger file is untouched.
            entries = ledger.load_ledger(ledger_dir)
            self.assertEqual(entries[0].get("status", "open"), "open")

    def test_cli_malformed_manifest_exit_one(self):
        record = make_record()
        with tempfile.TemporaryDirectory() as tmp:
            ledger_dir = self._write_ledger(tmp, [record])
            manifest_path = self._write_manifest(tmp, {"host": "amd-6"})
            rc = post.main(
                [
                    "verify",
                    "--ledger-dir",
                    str(ledger_dir),
                    "--manifest",
                    str(manifest_path),
                ]
            )
            self.assertEqual(rc, 1)


if __name__ == "__main__":
    unittest.main()
