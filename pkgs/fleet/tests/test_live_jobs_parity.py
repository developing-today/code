"""Named oracles: deterministic fake CLI streams, strict parsing, frozen SHA.

No daemon/network: the injected runner substitutes fake executables only after
checking the independent production argv. The subprocess capture is real.
"""

import contextlib
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location(
    "live_jobs_parity", Path(__file__).with_name("live_jobs_parity.py")
)
h = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(h)


class JobsParityTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.fleet = self.fake("fleet", b'{"jobs":[]}\n')
        self.legacy_fake = self.fake("legacy", b'{"jobs":[]}\n')
        self.legacy = Path(h.__file__).resolve().parents[1] / "laptop-agent-legacy.py"
        self.output = self.root / "evidence"
        self.argv = [
            "--fleet",
            str(self.fleet),
            "--legacy",
            str(self.legacy),
            "--output-dir",
            str(self.output),
            "--timeout",
            "1",
        ]
        self.calls = []

    def fake(self, name, stdout, stderr=b"", status=0):
        path = self.root / name
        path.write_text(
            f"#!{h.sys.executable}\nimport sys\nsys.stdout.buffer.write({stdout!r})\nsys.stderr.buffer.write({stderr!r})\nsys.exit({status})\n"
        )
        path.chmod(0o700)
        return path

    def runner(self, argv, directory, label, timeout):
        self.calls.append(argv)
        if label.startswith("legacy"):
            self.assertEqual(argv, [h.sys.executable, "-I", str(self.legacy), "jobs"])
            argv = [str(self.legacy_fake)]
        elif label in ("version", "capabilities"):
            self.assertEqual(
                argv,
                [
                    str(self.fleet),
                    "--version" if label == "version" else "capabilities",
                ],
            )
        else:
            self.assertEqual(argv, [str(self.fleet), "laptop-agent", "jobs"])
        return h.command(argv, directory, label, timeout)

    def report(self):
        return h.run(h.parse(self.argv), self.runner)

    def test_exact_stream_status_oracle_and_provenance(self):
        report = self.report()
        self.assertEqual(report["semantic_json"], "passed")
        self.assertEqual(report["byte_parity"], "passed")
        self.assertEqual(report["fleet_sha256"], h.digest(self.fleet))
        self.assertEqual(report["legacy_sha256"], h.digest(self.legacy))
        self.assertEqual(len(self.calls), 5)
        self.assertEqual(report["outcome"], "passed")
        self.assertEqual(
            Path(report["commands"][3]["stdout"]).read_bytes(), b'{"jobs":[]}\n'
        )
        self.assertEqual(json.loads((self.output / "report.json").read_text()), report)

    def test_semantic_json_oracle_is_not_byte_parity(self):
        self.fake("fleet", b'{\n "jobs": []\n}\n')
        report = self.report()
        self.assertEqual(report["semantic_json"], "passed")
        self.assertEqual(report["byte_parity"], "failed")

    def test_failure_model_nonzero_invalid_json_and_difference(self):
        for name, out, code, expected in (
            ("nonzero", b'{"jobs":[]}', 3, "unverified"),
            ("invalid", b"not JSON", 0, "failed"),
            ("different", b'{"jobs":[1]}', 0, "failed"),
            ("boolean", b'{"jobs":false}', 0, "failed"),
        ):
            with self.subTest(name=name):
                self.argv[5] = str(self.root / name)
                self.fake("fleet", out, b"diagnostic\n", code)
                report = self.report()
                self.assertEqual(report["semantic_json"], expected)
                self.assertEqual(report["byte_parity"], "failed")
                self.assertEqual(report["commands"][3]["status"], code)
                self.assertEqual(
                    Path(report["commands"][3]["stderr"]).read_bytes(), b"diagnostic\n"
                )

    def test_strict_usage_oracle_no_effects(self):
        for extra in (
            ["--unknown"],
            ["exec"],
            ["kill"],
            ["--time", "1"],
            ["--timeout"],
            ["--timeout=0"],
            ["--timeout=301"],
            ["--fleet=relative"],
            ["--legacy=relative"],
            ["--output-dir=relative"],
        ):
            with (
                self.subTest(extra=extra),
                patch.object(h.subprocess, "run") as run,
                contextlib.redirect_stderr(io.StringIO()),
            ):
                with self.assertRaises(SystemExit) as exc:
                    h.main(self.argv + extra)
                self.assertEqual(exc.exception.code, 2)
                run.assert_not_called()
                self.assertFalse(self.output.exists())

    def test_frozen_hash_oracle_rejects_selector_without_effects(self):
        self.argv[3] = str(self.legacy.with_name("laptop-agent.py"))
        with self.assertRaisesRegex(ValueError, "frozen"):
            self.report()
        self.assertFalse(self.output.exists())
        self.assertEqual(self.calls, [])

    def test_existing_directory_is_not_overwritten(self):
        self.output.mkdir()
        with self.assertRaises(FileExistsError):
            self.report()
        self.assertEqual(self.calls, [])

    def test_timeout_model_records_partial_streams_and_unverified(self):
        def timeout(argv, **kwargs):
            kwargs["stdout"].write(b"partial")
            kwargs["stderr"].write(b"timeout diagnostic")
            raise subprocess.TimeoutExpired(argv, 1)

        with patch.object(h.subprocess, "run", side_effect=timeout):
            report = self.report()
        self.assertEqual(report["semantic_json"], "unverified")
        self.assertEqual(report["byte_parity"], "unverified")
        for record in report["commands"]:
            self.assertIsNone(record["status"])
            self.assertIn("error", record)
            self.assertEqual(Path(record["stdout"]).read_bytes(), b"partial")

    def test_nonatomic_snapshot_oracle_and_metadata_gate(self):
        for change in ("unstable", "metadata"):
            with self.subTest(change=change):
                self.argv[5] = str(self.root / change)

                def runner(argv, directory, label, timeout):
                    if label == "legacy-after" and change == "unstable":
                        self.fake("legacy", b'{"jobs":[1]}')
                    record = self.runner(argv, directory, label, timeout)
                    if label == "capabilities" and change == "metadata":
                        record["status"] = 1
                    return record

                report = h.run(h.parse(self.argv), runner)
                self.assertEqual(report["outcome"], "unverified")
                if change == "unstable":
                    self.assertEqual(report["semantic_json"], "unverified")
                    self.assertEqual(report["snapshot"], "unstable")

    def test_provenance_change_invalidates_observation(self):
        def runner(*args):
            record = self.runner(*args)
            self.fleet.write_bytes(b"changed")
            return record

        report = h.run(h.parse(self.argv), runner)
        self.assertFalse(report["provenance_unchanged"])
        self.assertEqual(report["semantic_json"], "unverified")
        self.assertEqual(report["byte_parity"], "unverified")


if __name__ == "__main__":
    unittest.main()
