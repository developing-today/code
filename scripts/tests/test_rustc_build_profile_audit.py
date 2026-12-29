import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rustc_build_profile_audit import audit, validate_profile


class ValidateProfileTest(unittest.TestCase):
    def test_kernel_target_requires_no_redzone(self):
        self.assertTrue(validate_profile("x86_64-unknown-none-kernel", []))
        self.assertEqual(
            [], validate_profile("x86_64-unknown-none-kernel", ["-C", "no-redzone=y"])
        )

    def test_kernel_target_rejects_redzone(self):
        errors = validate_profile("thumbv7em-none-eabi", ["-Cno-redzone=n"])
        self.assertEqual(1, len(errors))
        self.assertIn("not preserved across interrupts", errors[0])

    def test_userspace_target_needs_no_redzone(self):
        self.assertEqual([], validate_profile("x86_64-unknown-linux-gnu", []))

    def test_soft_float_hard_float_contradictions(self):
        self.assertTrue(
            validate_profile(
                "armv7-unknown-linux-gnueabi",
                ["-C", "soft-float=y", "-C", "target-feature=+hard-float"],
            )
        )
        self.assertTrue(
            validate_profile("armv7-unknown-linux-gnueabihf", ["-Csoft-float=y"])
        )
        self.assertEqual(
            [],
            validate_profile(
                "armv7-unknown-linux-gnueabi",
                ["-Csoft-float=y", "-Cfloat-abi=soft"],
            ),
        )

    def test_no_prepopulate_passes_diagnostic_only(self):
        self.assertTrue(
            validate_profile("x86_64-unknown-linux-gnu", ["-Cno-prepopulate-passes"])
        )
        self.assertEqual(
            [],
            validate_profile(
                "x86_64-unknown-linux-gnu",
                ["-Cno-prepopulate-passes"],
                purpose="diagnostic-ir",
            ),
        )

    def test_unrecognised_values_rejected(self):
        self.assertTrue(
            validate_profile("x86_64-unknown-none-kernel", ["-Cno-redzone=maybe"])
        )


class AuditTest(unittest.TestCase):
    def run_audit(self, files):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name, text in files.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
            return audit(root)

    def test_prepopulate_in_config_flagged_doc_and_marker_exempt(self):
        findings = self.run_audit(
            {
                "config.toml": 'rustflags = ["-Cno-prepopulate-passes"]\n',
                "doc/note.toml": 'rustflags = ["-Cno-prepopulate-passes"]\n',
                "ok.toml": 'rustflags = ["-Cno-prepopulate-passes"] '
                "# build-profile-audit: allow diagnostic\n",
            }
        )
        self.assertEqual(1, len(findings))
        self.assertIn("config.toml:1", findings[0])


if __name__ == "__main__":
    unittest.main()
