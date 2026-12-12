#!/usr/bin/env python3
"""Offline firmware comparator tests.

Oracles: synthetic golden corpus, explicit decision-table model, and
fail-closed argument/configuration invariants. Never contacts real hardware.
"""

import copy
import importlib.util
import itertools
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/firmware_audit.py"
FIXTURES = Path(__file__).parent / "fixtures/firmware_audit"
SPEC = importlib.util.spec_from_file_location("firmware_audit", SCRIPT)
audit = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(audit)


class FirmwareAuditTests(unittest.TestCase):
    def setUp(self):
        self.baseline = json.loads((FIXTURES / "baseline.json").read_text())
        self.captures = json.loads((FIXTURES / "captures.json").read_text())

    def statuses(self, baseline=None, captures=None):
        report = audit.compare(
            self.baseline if baseline is None else baseline,
            self.captures if captures is None else captures,
        )
        return {f["field"]: f["status"] for f in report["findings"]}

    def test_golden_corpus_preserves_false_and_zero(self):
        # Oracle: every selected fixture value exactly equals its baseline.
        report = audit.compare(self.baseline, self.captures)
        self.assertTrue(report["compliant"])
        self.assertEqual(set(self.statuses().values()), {"match"})
        self.assertEqual(len(report["findings"]), 6)
        self.assertTrue(
            all(f["machine"] == "SYNTHETIC-core-01" for f in report["findings"])
        )

    def test_decision_table_generated_matrix(self):
        # Oracle: independent four-way decision table; removing evidence can
        # never improve compliance, and exceptions only accept exact values.
        for observed, exception in itertools.product(
            (None, "", 0, False, 5, 7, "5"), (False, True)
        ):
            with self.subTest(observed=observed, exception=exception):
                baseline = copy.deepcopy(self.baseline)
                captures = copy.deepcopy(self.captures)
                if not exception:
                    baseline["machines"][0]["exceptions"] = []
                captures["machines"][0]["settings"]["boot_delay"] = observed
                expected = (
                    "missing-evidence"
                    if observed is None or observed == ""
                    else "match"
                    if type(observed) is int and observed == 0
                    else "named-exception"
                    if exception and type(observed) is int and observed == 5
                    else "drift"
                )
                report = audit.compare(baseline, captures)
                findings = {f["field"]: f for f in report["findings"]}
                self.assertEqual(findings["settings.boot_delay"]["status"], expected)
                self.assertEqual(
                    report["compliant"], expected in ("match", "named-exception")
                )
                if expected == "named-exception":
                    self.assertTrue(findings["settings.boot_delay"]["reason"])

    def test_required_evidence_cannot_be_excused(self):
        # Oracle: each independently deleted mandatory item makes report fail.
        for section, key in (("bios", "version"), ("bmc", "firmware_version")):
            captures = copy.deepcopy(self.captures)
            del captures["machines"][0]["system"][section][key]
            self.assertFalse(audit.compare(self.baseline, captures)["compliant"])
        for value in (None, [], [""], ["  "]):
            captures = copy.deepcopy(self.captures)
            captures["machines"][0]["screenshots"] = value
            self.assertEqual(
                self.statuses(captures=captures)["screenshots"], "missing-evidence"
            )
        self.assertFalse(
            audit.compare(self.baseline, {"schema_version": 1, "machines": []})[
                "compliant"
            ]
        )

    def test_generated_order_and_unrelated_setting_invariants(self):
        # Oracle: ordering inputs and adding unselected settings cannot affect
        # selected-field results; baseline enumeration determines coverage.
        baseline = copy.deepcopy(self.baseline)
        captures = copy.deepcopy(self.captures)
        for index in range(12):
            b = copy.deepcopy(self.baseline["machines"][0])
            c = copy.deepcopy(self.captures["machines"][0])
            b["hostname"] = c["hostname"] = f"SYNTHETIC-{index}"
            baseline["machines"].append(b)
            captures["machines"].append(c)
        original = audit.compare(baseline, captures)
        baseline["machines"].reverse()
        captures["machines"].reverse()
        for machine in captures["machines"]:
            machine["settings"]["unselected"] = "ignored by explicit selection"
        self.assertEqual(original, audit.compare(baseline, captures))
        self.assertEqual(len(original["findings"]), 13 * 6)

    def test_malformed_configuration_fails_closed(self):
        # Oracle: malformed contract inputs raise ConfigError, never compliance.
        bad_pairs = []
        for field in ("system.bios.version", "system.bmc.firmware_version"):
            b = copy.deepcopy(self.baseline)
            del b["machines"][0]["expected"][field]
            bad_pairs.append((b, self.captures))
        for value in (None, "", " ", {}, [], float("nan")):
            b = copy.deepcopy(self.baseline)
            b["machines"][0]["expected"]["settings.boot_delay"] = value
            bad_pairs.append((b, self.captures))
        for reason in (None, "", " ", 1):
            b = copy.deepcopy(self.baseline)
            b["machines"][0]["exceptions"][0]["reason"] = reason
            bad_pairs.append((b, self.captures))
        for value in ("image.png", [12], {}, False):
            c = copy.deepcopy(self.captures)
            c["machines"][0]["screenshots"] = value
            bad_pairs.append((self.baseline, c))
        for side in ("baseline", "captures"):
            b, c = copy.deepcopy(self.baseline), copy.deepcopy(self.captures)
            doc = b if side == "baseline" else c
            doc["machines"].append(copy.deepcopy(doc["machines"][0]))
            bad_pairs.append((b, c))
        c = copy.deepcopy(self.captures)
        c["machines"][0]["hostname"] = "not-selected"
        bad_pairs.append((self.baseline, c))
        for b, c in bad_pairs:
            with self.subTest(baseline=b, captures=c):
                with self.assertRaises(audit.ConfigError):
                    audit.compare(b, c)

    def test_cli_parse_errors_precede_file_reads(self):
        # Oracle: no input reader call occurs for unknown/abbreviated options,
        # missing values, or stray positionals, even with nonexistent paths.
        args = ["--baseline", "missing", "--captures", "missing"]
        for extra in (["--typo"], ["stray"], ["--base", "x"], ["--captures"]):
            with (
                self.subTest(extra=extra),
                mock.patch.object(audit, "load_json") as load,
            ):
                with self.assertRaises(SystemExit) as error:
                    audit.main(args + extra)
                self.assertEqual(error.exception.code, 2)
                load.assert_not_called()

    def test_cli_exit_codes_and_strict_json(self):
        # Oracle: golden=0; drift/missing=1; malformed configuration=2.
        with tempfile.TemporaryDirectory() as directory:
            baseline = Path(directory) / "baseline.json"
            captures = Path(directory) / "captures.json"
            baseline.write_text(json.dumps(self.baseline))
            for value, code in ((0, 0), (5, 0), (7, 1), (None, 1)):
                c = copy.deepcopy(self.captures)
                c["machines"][0]["settings"]["boot_delay"] = value
                captures.write_text(json.dumps(c))
                result = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        str(SCRIPT),
                        f"--baseline={baseline}",
                        "--captures",
                        str(captures),
                    ],
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(result.returncode, code, result.stderr)
                self.assertEqual(json.loads(result.stdout)["compliant"], code == 0)
            for raw in (
                '{"schema_version":1,"schema_version":1}',
                '{"machines": NaN}',
                "{",
                "[]",
            ):
                baseline.write_text(raw)
                result = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        str(SCRIPT),
                        "--baseline",
                        str(baseline),
                        "--captures",
                        str(captures),
                    ],
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(result.returncode, 2, result.stdout)
                self.assertEqual(result.stdout, "")


if __name__ == "__main__":
    unittest.main()
