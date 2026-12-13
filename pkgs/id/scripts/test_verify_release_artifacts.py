"""Exercise the staged artifact readback command with synthetic local files."""
import hashlib
import json
import pathlib
import subprocess
import sys
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).with_name("verify-release-artifacts.py")


class VerifyReleaseArtifactsTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.directory = pathlib.Path(temp.name)
        self.module = self.directory / "mapped-local-guest"
        self.dependency = self.directory / "mapped-local-helper"
        self.manifest = self.directory / "fixture-manifest.json"
        self.module.write_bytes(b"guest")
        self.dependency.write_bytes(b"helper")
        doc = {"format": "id.release-artifacts.v1", "profile": "test-wasm",
               "module": self.entry("guest", self.module),
               "dependencies": [self.entry("helper", self.dependency)]}
        self.raw = (json.dumps(doc, indent=2) + "\n").encode()
        self.manifest.write_bytes(self.raw)

    @staticmethod
    def entry(name, path):
        return {"id": name, "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}

    def call(self, *flags, reverse=False):
        args = [f"guest={self.module}", f"helper={self.dependency}"]
        if reverse:
            args.reverse()
        return subprocess.run([sys.executable, str(SCRIPT), *flags,
                               str(self.manifest), "test-wasm", *args],
                              capture_output=True, text=True)

    def test_default_stays_compatible(self):
        result = self.call()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), {
            "artifact_count": 2, "profile": "test-wasm",
            "scope": "declared_digest_readback_only", "promoted": False})

    def test_receipt_binds_exact_bytes_and_omits_paths(self):
        result = self.call("--receipt")
        self.assertEqual(result.returncode, 0, result.stderr)
        receipt = json.loads(result.stdout)
        self.assertEqual(receipt["receipt_format"], "id.release-artifact-readback.v1")
        self.assertEqual(receipt["manifest_sha256"], hashlib.sha256(self.raw).hexdigest())
        self.assertEqual(receipt["checked_bytes"], 11)
        self.assertFalse(receipt["promoted"])
        self.assertEqual(self.call("--receipt", reverse=True).stdout, result.stdout)
        self.assertNotIn(str(self.directory), result.stdout)
        self.assertNotIn(self.module.name, result.stdout)
        compact = json.dumps(json.loads(self.raw), separators=(",", ":")).encode()
        self.manifest.write_bytes(compact)
        rebuilt = self.call("--receipt")
        self.assertEqual(rebuilt.returncode, 0, rebuilt.stderr)
        self.assertEqual(json.loads(rebuilt.stdout)["manifest_sha256"],
                         hashlib.sha256(compact).hexdigest())
        self.assertNotEqual(json.loads(rebuilt.stdout)["manifest_sha256"],
                            receipt["manifest_sha256"])

    def test_symlink_artifact_refused_even_with_matching_digest(self):
        # Regression for the lstat/open race: the mapped path itself is a
        # symlink to a file whose bytes match the declared digest. Following
        # it would validate the target; the verifier must refuse instead.
        target = self.directory / "symlink-target"
        target.write_bytes(b"helper")
        self.dependency.unlink()
        self.dependency.symlink_to(target)
        result = self.call("--receipt")
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, "")

    def test_symlink_manifest_refused(self):
        target = self.directory / "manifest-target.json"
        target.write_bytes(self.raw)
        self.manifest.unlink()
        self.manifest.symlink_to(target)
        result = self.call()
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, "")

    def test_refused_artifact_has_no_receipt(self):
        self.dependency.write_bytes(b"changed")
        result = self.call("--receipt")
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, "")
        self.assertIn("artifact digest mismatch: helper", result.stderr)


if __name__ == "__main__":
    unittest.main()
