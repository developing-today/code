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

    def test_symlinked_artifact_is_refused(self):
        # Regression (code#24697): an artifact path that is (or is swapped
        # to) a symlink must not be followed, even when the symlink target
        # holds exactly the declared bytes.
        target = self.directory / "elsewhere-helper"
        target.write_bytes(b"helper")
        self.dependency.unlink()
        self.dependency.symlink_to(target)
        result = self.call("--receipt")
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, "")

    def test_symlinked_manifest_is_refused(self):
        target = self.directory / "elsewhere-manifest.json"
        target.write_bytes(self.raw)
        self.manifest.unlink()
        self.manifest.symlink_to(target)
        result = self.call("--receipt")
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, "")

    def test_swap_after_check_cannot_redirect_open(self):
        # Deterministic form of the code#24697 race: if anything performs
        # a name-based check on the victim path, the check itself swaps
        # the path for a symlink to different bytes. Reading must still
        # return the checked object's bytes, never the symlink target's.
        import importlib.util
        import unittest.mock
        spec = importlib.util.spec_from_file_location("verify_release_artifacts", SCRIPT)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        victim = self.directory / "swap-artifact"
        victim.write_bytes(b"checked")
        target = self.directory / "swap-target"
        target.write_bytes(b"swapped")
        original_lstat = pathlib.Path.lstat
        swapped = []

        def swapping_lstat(self_path, *args, **kwargs):
            result = original_lstat(self_path, *args, **kwargs)
            if self_path == victim and not swapped:
                swapped.append(True)
                victim.unlink()
                victim.symlink_to(target)
            return result

        with unittest.mock.patch.object(pathlib.Path, "lstat", swapping_lstat):
            with module.open_regular(victim) as stream:
                data = stream.read()
        self.assertEqual(data, b"checked")

    def test_readback_enforces_the_combined_artifact_byte_budget(self):
        import importlib.util
        import unittest.mock

        spec = importlib.util.spec_from_file_location("verify_release_artifacts", SCRIPT)
        verifier = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(verifier)
        args = [f"guest={self.module}", f"helper={self.dependency}"]

        # The two mapped files individually fit both budgets (5 and 6 bytes).
        with unittest.mock.patch.object(verifier, "MAX_BYTES", 11):
            self.assertEqual(verifier.readback(self.manifest, "test-wasm", args),
                             (2, hashlib.sha256(self.raw).hexdigest(), 11))
        with unittest.mock.patch.object(verifier, "MAX_BYTES", 10):
            with self.assertRaisesRegex(ValueError, "combined artifact bytes exceed"):
                verifier.readback(self.manifest, "test-wasm", args)

    def test_dependency_free_receipt_is_profile_specific(self):
        manifest = json.loads(self.raw)
        manifest["dependencies"] = []
        raw = json.dumps(manifest).encode()
        self.manifest.write_bytes(raw)

        def readback(profile, *mappings):
            return subprocess.run(
                [sys.executable, str(SCRIPT), "--receipt", str(self.manifest), profile,
                 f"guest={self.module}", *mappings],
                capture_output=True,
                text=True,
            )

        accepted = readback("test-wasm")
        self.assertEqual(accepted.returncode, 0, accepted.stderr)
        self.assertEqual(json.loads(accepted.stdout), {
            "artifact_count": 1,
            "profile": "test-wasm",
            "scope": "declared_digest_readback_only",
            "promoted": False,
            "receipt_format": "id.release-artifact-readback.v1",
            "manifest_sha256": hashlib.sha256(raw).hexdigest(),
            "checked_bytes": 5,
        })

        wrong_profile = readback("other-wasm")
        self.assertEqual(wrong_profile.returncode, 2)
        self.assertEqual(wrong_profile.stdout, "")
        self.assertIn("runtime profile does not match", wrong_profile.stderr)

        extra_mapping = readback("test-wasm", f"helper={self.dependency}")
        self.assertEqual(extra_mapping.returncode, 2)
        self.assertEqual(extra_mapping.stdout, "")
        self.assertIn("exactly one explicit path", extra_mapping.stderr)

    def test_refused_artifact_has_no_receipt(self):
        self.dependency.write_bytes(b"changed")
        result = self.call("--receipt")
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, "")
        self.assertIn("artifact digest mismatch: helper", result.stderr)



    def test_abbreviated_receipt_flag_is_rejected(self):
        # Operator script argument contract (#3352): allow_abbrev=False rejects
        # partial flag prefixes such as --rec with exit code 2 and empty stdout.
        result = self.call("--rec")
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, "")
        self.assertIn("unrecognized arguments: --rec", result.stderr)


if __name__ == "__main__":
    unittest.main()
