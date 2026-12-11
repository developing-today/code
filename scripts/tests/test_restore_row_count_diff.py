#!/usr/bin/env python3
"""Contract tests for restore-row-count-diff.sh (#12788, #22058).

Oracle: the operator-script argument contract
(doc/agents/operator-script-argument-contract.md, #3352) and the
script's own header — a value option with no value, or with a value
that is itself an option, is a usage error: the usage message on
stderr and exit 2, never a raw bash error. A well-formed invocation
still runs the gate.
"""

import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "fleet" / "restore-row-count-diff.sh"


def run_diff(args):
    return subprocess.run(
        ["bash", str(SCRIPT), *args],
        text=True,
        capture_output=True,
        check=False,
    )


class TestRestoreRowCountDiffArgs(unittest.TestCase):
    def test_missing_option_value_is_a_usage_error(self):
        for option in ("--manifest", "--live", "--inventory"):
            with self.subTest(option=option):
                result = run_diff([option])
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn("usage:", result.stderr)
                self.assertNotIn("unbound variable", result.stderr)

    def test_option_looking_value_is_not_consumed(self):
        result = run_diff(["--manifest", "--live", "/path"])
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("usage:", result.stderr)
        self.assertNotIn("unknown argument: /path", result.stderr)

    def test_unknown_argument_is_a_usage_error(self):
        result = run_diff(["--bogus"])
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("unknown argument: --bogus", result.stderr)

    def test_matching_counts_pass_the_gate(self):
        with tempfile.TemporaryDirectory(prefix="row-count-diff-") as tmp:
            manifest = Path(tmp) / "manifest.tsv"
            manifest.write_text(
                "table\tsource_count\tdisposition\tallowed_delta\tnote\n"
                "t1\t5\tload\t0\t\n"
            )
            live = Path(tmp) / "live.tsv"
            live.write_text("table\tlive_count\nt1\t5\n")
            result = run_diff(["--manifest", str(manifest), "--live", str(live)])
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("GATE PASSED", result.stdout)


class TestMalformedCounts(unittest.TestCase):
    """#22058 oracle: the gate must reject malformed numeric fields
    with the documented input-error status (exit 2) instead of
    coercing them to 0 — a nonnumeric/blank source count coerced to
    zero used to match a zero live count and report GATE PASSED for
    an unrestorable manifest."""

    def run_gate(self, tmp, manifest_text, live_text, inventory_text=None):
        manifest = Path(tmp) / "manifest.tsv"
        manifest.write_text(manifest_text)
        live = Path(tmp) / "live.tsv"
        live.write_text(live_text)
        args = ["--manifest", str(manifest), "--live", str(live)]
        if inventory_text is not None:
            inventory = Path(tmp) / "inventory.txt"
            inventory.write_text(inventory_text)
            args += ["--inventory", str(inventory)]
        return run_diff(args)

    def assert_input_error(self, result):
        self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
        self.assertIn("INPUT ERROR", result.stderr)
        self.assertNotIn("GATE PASSED", result.stdout)

    def test_nonnumeric_source_count_is_an_input_error(self):
        with tempfile.TemporaryDirectory(prefix="row-count-diff-") as tmp:
            result = self.run_gate(
                tmp,
                "table\tsource_count\tdisposition\tallowed_delta\tnote\n"
                "t1\tmany\tload\t0\t\n",
                "table\tlive_count\nt1\t0\n",
            )
            self.assert_input_error(result)

    def test_blank_source_count_does_not_match_zero_live(self):
        # The exact false-pass from #22058: blank source coerced to 0
        # == live 0 -> GATE PASSED on an invalid export.
        with tempfile.TemporaryDirectory(prefix="row-count-diff-") as tmp:
            result = self.run_gate(
                tmp,
                "table\tsource_count\tdisposition\tallowed_delta\tnote\n"
                "t1\t\tload\t0\t\n",
                "table\tlive_count\nt1\t0\n",
            )
            self.assert_input_error(result)

    def test_malformed_live_count_is_an_input_error(self):
        with tempfile.TemporaryDirectory(prefix="row-count-diff-") as tmp:
            result = self.run_gate(
                tmp,
                "table\tsource_count\tdisposition\tallowed_delta\tnote\n"
                "t1\t5\tload\t0\t\n",
                "table\tlive_count\nt1\tfive\n",
            )
            self.assert_input_error(result)

    def test_malformed_allowed_delta_is_an_input_error(self):
        with tempfile.TemporaryDirectory(prefix="row-count-diff-") as tmp:
            result = self.run_gate(
                tmp,
                "table\tsource_count\tdisposition\tallowed_delta\tnote\n"
                "t1\t5\tload\t-1\tsome note\n",
                "table\tlive_count\nt1\t5\n",
            )
            self.assert_input_error(result)

    def test_wrong_header_is_an_input_error(self):
        with tempfile.TemporaryDirectory(prefix="row-count-diff-") as tmp:
            result = self.run_gate(
                tmp,
                "table\tcount\tdisposition\tallowed_delta\tnote\n"
                "t1\t5\tload\t0\t\n",
                "table\tlive_count\nt1\t5\n",
            )
            self.assert_input_error(result)

    def test_malformed_count_with_inventory_is_an_input_error(self):
        with tempfile.TemporaryDirectory(prefix="row-count-diff-") as tmp:
            result = self.run_gate(
                tmp,
                "table\tsource_count\tdisposition\tallowed_delta\tnote\n"
                "t1\t5.5\tload\t0\t\n",
                "table\tlive_count\nt1\t5\n",
                inventory_text="t1\n",
            )
            self.assert_input_error(result)

    def test_valid_surplus_still_passes(self):
        # Post-cutover surplus stays a pass (#22058: preserve valid
        # behaviour while rejecting malformed input).
        with tempfile.TemporaryDirectory(prefix="row-count-diff-") as tmp:
            result = self.run_gate(
                tmp,
                "table\tsource_count\tdisposition\tallowed_delta\tnote\n"
                "t1\t5\tload\t0\t\n",
                "table\tlive_count\nt1\t7\n",
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("GATE PASSED", result.stdout)

    def test_explained_delta_still_passes(self):
        with tempfile.TemporaryDirectory(prefix="row-count-diff-") as tmp:
            result = self.run_gate(
                tmp,
                "table\tsource_count\tdisposition\tallowed_delta\tnote\n"
                "t1\t5\tload\t2\tarchived rows explained\n",
                "table\tlive_count\nt1\t3\n",
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("GATE PASSED", result.stdout)


if __name__ == "__main__":
    unittest.main()
