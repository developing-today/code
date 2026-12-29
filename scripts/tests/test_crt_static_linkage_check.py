"""crt-static linkage verification tests (#25274)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "crt_static_linkage_check.py"
spec = importlib.util.spec_from_file_location("crt_static_linkage_check", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)
A = mod.ArtifactReport
B = mod.BuildScriptReport


class CrtStaticLinkageTest(unittest.TestCase):
    def test_statically_linked_ldd_passes(self):
        self.assertEqual(
            mod.check_artifact(A("fleet", "ldd", "\tstatically linked\n")), []
        )

    def test_dynamic_glibc_in_static_build_flagged_and_named(self):
        out = (
            "\tlinux-vdso.so.1 (0x00007ffd00000000)\n"
            "\tlibc.so.6 => /lib/x86_64-linux-gnu/libc.so.6 (0x00007f0000000000)\n"
            "\t/lib64/ld-linux-x86-64.so.2 (0x00007f0000000000)\n"
        )
        findings = mod.check_artifact(A("fleet", "ldd", out))
        self.assertTrue(any("fleet" in f and "libc.so.6" in f for f in findings))
        self.assertTrue(any("ld-linux" in f for f in findings))

    def test_readelf_needed_dynamic_crt_flagged(self):
        out = (
            " 0x0000000000000001 (NEEDED)             "
            "Shared library: [libstdc++.so.6]\n"
            " 0x0000000000000001 (NEEDED)             "
            "Shared library: [libfoo.so.1]\n"
        )
        findings = mod.check_artifact(A("app", "readelf", out))
        self.assertEqual(len(findings), 1)
        self.assertIn("libstdc++.so.6", findings[0])

    def test_readelf_no_needed_passes(self):
        out = " 0x000000000000000e (SONAME)             Library soname: [x]\n"
        # No NEEDED entries at all: no evidence collected -> unverified.
        findings = mod.check_artifact(A("app", "readelf", out))
        self.assertTrue(any("unverified" in f for f in findings))

    def test_dumpbin_ucrt_flagged(self):
        out = (
            "Microsoft (R) COFF/PE Dumper\n"
            "  Image has the following dependencies:\n\n"
            "    KERNEL32.dll\n"
            "    api-ms-win-crt-runtime-l1-1-0.dll\n"
            "    VCRUNTIME140.dll\n\n"
            "  Summary\n"
        )
        findings = mod.check_artifact(A("fleet.exe", "dumpbin", out))
        self.assertTrue(any("api-ms-win-crt" in f for f in findings))
        self.assertTrue(any("vcruntime140.dll" in f for f in findings))
        self.assertFalse(any("kernel32" in f for f in findings))

    def test_non_static_artifact_not_flagged(self):
        out = "\tlibc.so.6 => /lib/libc.so.6 (0x00007f0000000000)\n"
        self.assertEqual(
            mod.check_artifact(A("tool", "ldd", out, crt_static=False)), []
        )

    def test_build_rs_cc_without_feature_propagation_flagged(self):
        src = 'fn main() { cc::Build::new().file("x.c").compile("x"); }'
        findings = mod.check_build_script(B("build.rs", src))
        self.assertTrue(any("CARGO_CFG_TARGET_FEATURE" in f for f in findings))

    def test_build_rs_with_crt_static_propagation_passes(self):
        src = (
            'fn main() { let f = std::env::var("CARGO_CFG_TARGET_FEATURE")'
            ".unwrap_or_default(); let mut b = cc::Build::new(); "
            'if f.split(",").any(|x| x == "crt-static") '
            '{ b.static_crt(true); } b.file("x.c").compile("x"); }'
        )
        self.assertEqual(mod.check_build_script(B("build.rs", src)), [])

    def test_build_rs_missing_extra_feature_flagged(self):
        src = (
            'fn main() { let f = std::env::var("CARGO_CFG_TARGET_FEATURE")'
            '.unwrap_or_default(); let _ = f.contains("crt-static"); '
            'cc::Build::new().file("x.c").compile("x"); }'
        )
        findings = mod.check_build_script(B("build.rs", src, extra_features=("avx2",)))
        self.assertTrue(any("avx2" in f for f in findings))


if __name__ == "__main__":
    unittest.main()
