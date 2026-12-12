"""Boundary tests for verify_signed_names.verify (#23543).

Only malformed-argument refusal is covered here; the happy path needs the
trusted signer/verifier binaries and runs via the module CLI.
"""
import tempfile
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


if __name__ == "__main__":
    unittest.main()
