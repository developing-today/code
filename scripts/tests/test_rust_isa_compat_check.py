import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rust_isa_compat_check import audit_rustflags, audit_cargo_config


class RustIsaCompat(unittest.TestCase):
    def rules(self, flags, **kw):
        return {f["rule"] for f in audit_rustflags(flags, **kw)}

    def test_native_is_error_when_portable(self):
        findings = audit_rustflags("-C target-cpu=native")
        self.assertEqual(findings[0]["severity"], "error")
        self.assertIn("tune-cpu", findings[0]["suggestion"])

    def test_native_ok_when_not_portable(self):
        self.assertEqual(audit_rustflags("-C target-cpu=native", portable=False), [])

    def test_baseline_plus_tune_is_clean(self):
        self.assertEqual(
            audit_rustflags("-C target-cpu=x86-64-v2 -C tune-cpu=znver4"), []
        )

    def test_high_end_cpu_warns(self):
        self.assertIn(
            "target-cpu-above-baseline", self.rules("-Ctarget-cpu=skylake-avx512")
        )

    def test_tune_native_is_note_only(self):
        findings = audit_rustflags("-C tune-cpu=native")
        self.assertEqual([f["severity"] for f in findings], ["note"])

    def test_high_target_feature_warns(self):
        self.assertIn(
            "target-feature-above-baseline", self.rules("-C target-feature=+avx512f")
        )

    def test_negative_feature_is_clean(self):
        self.assertEqual(audit_rustflags("-C target-feature=-avx512f"), [])

    def test_cargo_config_array(self):
        text = '[build]\nrustflags = ["-C", "target-cpu=native"]\n'
        self.assertIn(
            "target-cpu-native", {f["rule"] for f in audit_cargo_config(text)}
        )


if __name__ == "__main__":
    unittest.main()
