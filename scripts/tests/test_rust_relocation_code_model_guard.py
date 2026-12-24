import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rust_relocation_code_model_guard import RelocationError, audit_matrix, audit_target

MUSL = "x86_64-unknown-linux-musl"
GNU = "x86_64-unknown-linux-gnu"


class RelocationTests(unittest.TestCase):
    def test_musl_static_pie_clean(self):
        self.assertEqual(
            audit_target(MUSL, relocation="pie", code_model="small", crt_static=True),
            [],
        )

    def test_bin_not_pie_needs_reason(self):
        self.assertIn("relocation-bin-not-pie", audit_target(GNU, relocation="static"))
        self.assertNotIn(
            "relocation-bin-not-pie",
            audit_target(GNU, relocation="static", reason="initramfs, no ASLR"),
        )

    def test_lib_not_pic(self):
        self.assertIn(
            "relocation-lib-not-pic",
            audit_target(GNU, relocation="static", artifact="cdylib"),
        )
        self.assertEqual(audit_target(GNU, relocation="pic", artifact="cdylib"), [])

    def test_large_code_model_needs_evidence(self):
        self.assertIn(
            "code-model-large-without-size-evidence",
            audit_target(MUSL, relocation="pie", code_model="large"),
        )
        self.assertEqual(
            audit_target(
                MUSL, relocation="pie", code_model="large", size_evidence_mb=2100
            ),
            [],
        )

    def test_medium_code_model_needs_reason(self):
        self.assertIn(
            "code-model-medium-without-reason",
            audit_target(MUSL, relocation="pie", code_model="medium"),
        )
        self.assertEqual(
            audit_target(
                MUSL,
                relocation="pie",
                code_model="medium",
                reason="text > 2GiB with LTO",
            ),
            [],
        )

    def test_crt_static_hazards(self):
        got = audit_target(GNU, relocation="pie", crt_static=True, dlopen_plugins=True)
        self.assertIn("crt-static-with-dlopen-plugins", got)
        self.assertIn("crt-static-glibc-nss-hazard", got)
        self.assertIn("crt-static-pie-glibc", got)

    def test_dynamic_musl_and_static_shared_lib(self):
        self.assertIn(
            "crt-dynamic-musl-loader-dependency",
            audit_target(MUSL, relocation="pie", crt_static=False),
        )
        self.assertIn(
            "crt-static-shared-library",
            audit_target(MUSL, relocation="pic", artifact="cdylib", crt_static=True),
        )

    def test_unknown_values_and_matrix(self):
        got = audit_target(MUSL, relocation="wobbly", code_model="huge")
        self.assertIn("relocation-model-unknown-value", got)
        self.assertIn("code-model-unknown-value", got)
        rows = [
            {"target": MUSL, "relocation": "pie"},
            {"target": MUSL, "relocation": "pie"},
            {},
        ]
        findings = audit_matrix(rows)
        self.assertIn(f"matrix-duplicate-target-{MUSL}", findings)
        self.assertIn("matrix-row-missing-target", findings)
        with self.assertRaises(RelocationError):
            audit_target(MUSL, artifact="widget")


if __name__ == "__main__":
    unittest.main()
