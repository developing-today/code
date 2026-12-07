"""Hermetic oracles: known fixture model, exact receipts, strict no-I/O parsing.

No network, daemon or candidate build: the injected runner models independent
fetches and adversarial transport/corruption outcomes, not a selector.
"""

import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location(
    "live_fetch_parity", Path(__file__).with_name("live_fetch_parity.py")
)
h = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(h)
FIXTURE = bytes(range(31)) * 5
SHA = hashlib.sha256(FIXTURE).hexdigest()


class ParityTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.fleet = self.root / "fleet"
        self.fleet.write_bytes(b"explicit candidate")
        self.output = self.root / "evidence"
        self.argv = [
            "--fleet",
            str(self.fleet),
            "--legacy",
            str(Path(h.__file__).resolve().parents[1] / "laptop-agent-legacy.py"),
            "--remote-file",
            "/immutable/fixture",
            "--expected-sha256",
            SHA,
            "--fixture-size",
            str(len(FIXTURE)),
            "--chunk",
            "17",
            "--output-dir",
            str(self.output),
        ]
        self.calls = []
        self.fault = None

    def runner(self, argv, directory, label, timeout):
        self.calls.append(argv)
        stdout, stderr, status = b"", b"", 0
        if label in ("version", "capabilities"):
            stdout = b"fake version" if label == "version" else b'{"domains": []}'
        else:
            out = Path(argv[-1])
            offset = out.stat().st_size if out.exists() else 0
            if offset > len(FIXTURE):
                stderr = (
                    f"laptop-agent: local {out} is {offset} bytes but remote /immutable/fixture is only {len(FIXTURE)}; refusing to append — remove or rename the local file and retry\n"
                ).encode()
                status = 1
            else:
                with out.open("ab") as stream:
                    stream.write(FIXTURE[offset:])
                trips = max(1, (len(FIXTURE) - offset + 16) // 17)
                stderr = (
                    f"fetched {len(FIXTURE)} bytes from /immutable/fixture -> {out} in {trips} round trip(s)"
                    + (f" (resumed from offset {offset})" if offset else "")
                    + "\n"
                ).encode()
        if self.fault:
            stdout, stderr, status = self.fault(label, argv, stdout, stderr, status)
        outlog, errlog = (
            directory / (label + ".stdout"),
            directory / (label + ".stderr"),
        )
        outlog.write_bytes(stdout)
        errlog.write_bytes(stderr)
        return {
            "argv": argv,
            "status": status,
            "stdout": str(outlog),
            "stderr": str(errlog),
        }

    def run_model(self):
        return h.run(h.parse(self.argv), self.runner)

    def test_known_fixture_model_all_cases_and_independent_argv(self):
        report = self.run_model()
        self.assertEqual(report["outcome"], "passed")
        self.assertEqual(len(report["cases"]), 8)
        self.assertEqual(self.calls[2][:3], [h.sys.executable, "-I", self.argv[3]])
        self.assertEqual(self.calls[3][:2], [str(self.fleet), "laptop-agent"])
        self.assertEqual(
            json.loads((self.output / "report.json").read_text())["fleet_sha256"],
            h.digest(self.fleet),
        )
        self.assertTrue(
            all(
                "fetch" in a or a[-1] in ("--version", "capabilities")
                for a in self.calls
            )
        )

    def test_strict_usage_oracle_no_io_for_invalid_arguments(self):
        invalid = [
            ["--unknown"],
            ["stray"],
            ["--chunk"],
            ["--ch", "2"],
            ["--chunk=0"],
            ["--fixture-size=0"],
            ["--timeout=301"],
            ["--fleet=relative"],
            ["--remote-file=relative"],
            ["--expected-sha256=bad"],
        ]
        for extra in invalid:
            with (
                self.subTest(extra=extra),
                patch.object(h, "run") as run,
                contextlib.redirect_stderr(io.StringIO()),
            ):
                with self.assertRaises(SystemExit) as exc:
                    h.main(self.argv + extra)
                self.assertEqual(exc.exception.code, 2)
                run.assert_not_called()
        self.assertFalse(self.output.exists())

    def test_existing_output_refused_without_subprocess(self):
        self.output.mkdir()
        with self.assertRaises(FileExistsError):
            self.run_model()
        self.assertEqual(self.calls, [])

    def test_selector_rejected_before_output_or_subprocess(self):
        self.argv[3] = str(Path(h.__file__).resolve().parents[1] / "laptop-agent.py")
        with self.assertRaisesRegex(ValueError, "frozen"):
            self.run_model()
        self.assertFalse(self.output.exists())
        self.assertEqual(self.calls, [])

    def test_corrupt_success_never_passes_and_cannot_seed_resume(self):
        def fault(label, argv, stdout, stderr, status):
            if label == "legacy-fresh":
                Path(argv[-1]).write_bytes(b"X" * len(FIXTURE))
            return stdout, stderr, status

        self.fault = fault
        report = self.run_model()
        self.assertEqual(report["outcome"], "failed")
        self.assertEqual(len(self.calls), 4)
        self.assertEqual(report["cases"][-1]["outcome"], "unverified")

    def test_transport_failure_and_timeout_are_not_overshoot_evidence(self):
        for status in (1, None):
            with self.subTest(status=status):
                self.output = self.root / ("run" + str(status))
                self.argv[-1] = str(self.output)
                self.fault = lambda label, argv, out, err, code: (
                    (out, b"transport unavailable", status)
                    if label.endswith("overshoot")
                    else (out, err, code)
                )
                self.assertEqual(self.run_model()["outcome"], "unverified")

    def test_wrong_refusal_or_mutation_never_passes(self):
        for change in ("wording", "bytes", "status", "receipt"):
            with self.subTest(change=change):
                self.argv[-1] = str(self.root / change)

                def fault(label, argv, stdout, stderr, status):
                    if label == "candidate-overshoot":
                        if change == "wording":
                            stderr = b"refusing to append\n"
                        elif change == "bytes":
                            Path(argv[-1]).write_bytes(b"damaged")
                        elif change == "status":
                            status = 0
                    if change == "receipt" and label == "candidate-resume":
                        stderr = b"fetched without observing resume\n"
                    return stdout, stderr, status

                self.fault = fault
                self.assertNotEqual(self.run_model()["outcome"], "passed")

    def test_failed_metadata_and_changed_candidate_never_pass(self):
        for change in ("metadata", "candidate"):
            with self.subTest(change=change):
                self.argv[-1] = str(self.root / change)

                def fault(label, argv, stdout, stderr, status):
                    if change == "metadata" and label == "capabilities":
                        status = 1
                    if change == "candidate" and label == "candidate-complete":
                        self.fleet.write_bytes(b"replaced")
                    return stdout, stderr, status

                self.fault = fault
                self.assertEqual(self.run_model()["outcome"], "unverified")

    def test_command_timeout_records_status_none_and_raw_evidence(self):
        self.output.mkdir()
        with patch.object(
            h.subprocess, "run", side_effect=subprocess.TimeoutExpired(["fake"], 1)
        ):
            record = h.command(["fake"], self.output, "timeout", 1)
        self.assertIsNone(record["status"])
        self.assertIn("error", record)
        self.assertTrue(Path(record["stderr"]).exists())
        self.assertIn("finished", record)


if __name__ == "__main__":
    unittest.main()
