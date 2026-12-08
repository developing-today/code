"""Oracle: committed Gate A provenance and fail-closed runner state transitions.

No model, compiler or network is used here; inference belongs on the laptop.
Run: python3 -I pkgs/atlas-search/tests/test_gate_a_runner.py
"""

import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location(
    "gate_a_runner", ROOT / "tools/run_gate_a.py"
)
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)


class GateARunnerTests(unittest.TestCase):
    def test_cli_rejects_unaccounted_arguments_before_side_effects(self):
        # Oracle: the operator-script strict argument contract (#3352).
        for args in (
            [],
            ["--laptop", "stray"],
            ["--laptop", "--typo"],
            ["--laptop", "--model-dir"],
        ):
            with self.subTest(args=args), patch.object(runner, "run_gate") as run:
                with self.assertRaises(SystemExit) as error:
                    runner.main(args)
                self.assertEqual(error.exception.code, 2)
                run.assert_not_called()

    def test_runtime_must_match_fixture_provenance(self):
        # Oracle: version-matched Gate A contract (#6663), not ambient ORT.
        with self.assertRaises(RuntimeError):
            runner.require_runtime(None, "1.31.1")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name, accepted in (
                ("libonnxruntime.so.1.31.1", True),
                ("libonnxruntime.so.1.27.1", False),
                ("libonnxruntime.so", False),
            ):
                library = root / name
                library.touch()
                if accepted:
                    self.assertEqual(runner.require_runtime(library, "1.31.1"), library)
                else:
                    with self.assertRaises(RuntimeError):
                        runner.require_runtime(library, "1.31.1")

    def test_bad_download_is_never_promoted(self):
        # Oracle: fixture sha256; a bad response must leave no final artifact.
        import io

        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory) / "model.onnx"
            with patch.object(
                runner.urllib.request, "urlopen", return_value=io.BytesIO(b"wrong")
            ):
                with self.assertRaises(RuntimeError):
                    runner.provision_file(
                        "https://example.invalid/model", target, "0" * 64
                    )
            self.assertFalse(target.exists())
            self.assertEqual(list(target.parent.iterdir()), [])

    def test_verified_model_is_reused_without_network(self):
        # Oracle: sha256 identity, not mere file existence.
        import hashlib

        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory) / "model.onnx"
            target.write_bytes(b"verified")
            with patch.object(runner.urllib.request, "urlopen") as request:
                runner.provision_file(
                    "unused", target, hashlib.sha256(b"verified").hexdigest()
                )
                request.assert_not_called()

    def test_mutation_changes_only_one_expected_bit(self):
        # Oracle: single_bits is the committed Python-produced vector oracle.
        original = json.loads((ROOT / "fixtures/embed-probes.json").read_text())
        mutant = runner.mutate_fixture(original)
        self.assertEqual(
            mutant["probes"][0]["single_bits"][0],
            original["probes"][0]["single_bits"][0] ^ 1,
        )
        mutant["probes"][0]["single_bits"][0] ^= 1
        self.assertEqual(mutant, original)

    def test_gate_requires_real_execution_and_specific_negative_failure(self):
        # Oracle: positive test executed; only the delta assertion kills mutant.
        success = "test gate_a_bit_identity ... ok\n1 passed; 0 failed; 0 ignored"
        mismatch = (
            "test gate_a_bit_identity ... FAILED\nGate A FAILED — per-probe deltas"
        )
        for positive, negative, accepted in (
            ((0, success), (101, mismatch), True),
            ((0, "0 passed; 0 failed; 1 filtered out"), (101, mismatch), False),
            ((0, success), (0, success), False),
            ((0, success), (101, "could not compile atlas-embed"), False),
            ((101, "load embedder failed"), (101, mismatch), False),
        ):
            with (
                self.subTest(positive=positive, negative=negative),
                tempfile.TemporaryDirectory() as directory,
            ):
                calls = []

                def execute(command, **kwargs):
                    calls.append(kwargs["env"])
                    code, stdout = (positive, negative)[len(calls) - 1]
                    return subprocess.CompletedProcess(command, code, stdout)

                with patch.object(runner.subprocess, "run", side_effect=execute):
                    if accepted:
                        runner.check_pair(ROOT, Path(directory), {})
                        self.assertEqual(len(calls), 2)
                        self.assertNotEqual(
                            calls[0]["ATLAS_GATE_A_FIXTURES"],
                            calls[1]["ATLAS_GATE_A_FIXTURES"],
                        )
                    else:
                        with self.assertRaises(RuntimeError):
                            runner.check_pair(ROOT, Path(directory), {})
                self.assertEqual(list(Path(directory).iterdir()), [])


if __name__ == "__main__":
    unittest.main()
