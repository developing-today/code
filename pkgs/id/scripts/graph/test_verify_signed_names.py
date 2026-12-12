"""Boundary tests for verify_signed_names.verify (#23543).

Only malformed-argument refusal is covered here; the happy path needs the
trusted signer/verifier binaries and runs via the module CLI.
"""
import subprocess
import tempfile
import unittest.mock
import unittest
from pathlib import Path

from verify_signed_names import verify


class VerifyBoundaryTest(unittest.TestCase):
    def test_surrogate_arguments_fail_closed_before_writes(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with self.assertRaisesRegex(ValueError, "expected a non-empty root"):
                verify("bad\ud800root", "signer", "verifier")
            with self.assertRaisesRegex(ValueError, "expected a non-empty signer path"):
                verify(root, "bad\ud800signer", "verifier")
            with self.assertRaisesRegex(ValueError, "expected a non-empty verifier path"):
                verify(root, "signer", "bad\ud800verifier")
            self.assertEqual(list(root.iterdir()), [])


    def test_overlong_and_non_directory_paths_fail_closed_before_writes(self):
        # BE779 oracle: 4096-byte path cap (as in verify_local_model) and
        # an existing root directory; no OSError leaks, nothing written.
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            afile = root / "afile"
            afile.write_text("x")
            for bad_root in ("x" * 4097, root / "missing", afile):
                with self.subTest(root=bad_root), \
                        self.assertRaisesRegex(ValueError, "root directory"):
                    verify(bad_root, "signer", "verifier")
            with self.assertRaisesRegex(ValueError, "expected a non-empty signer path"):
                verify(root, "x" * 4097, "verifier")
            with self.assertRaisesRegex(ValueError, "expected a non-empty verifier path"):
                verify(root, "signer", "x" * 4097)
            self.assertEqual([p.name for p in root.iterdir()], ["afile"])

    def test_hung_cli_times_out_as_value_error(self):
        # Boundary (#24153): cli() bounds graph.py (and the external
        # signer/verifier it invokes) with a timeout and converts
        # TimeoutExpired to ValueError.
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with unittest.mock.patch(
                    "verify_signed_names.subprocess.run",
                    side_effect=subprocess.TimeoutExpired("graph.py", 60)) as run:
                with self.assertRaisesRegex(ValueError, "timed out"):
                    verify(root, "signer", "verifier")
            self.assertEqual(run.call_args.kwargs["timeout"], 60)


if __name__ == "__main__":
    unittest.main()
