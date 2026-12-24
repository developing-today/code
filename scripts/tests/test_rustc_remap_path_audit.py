import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rustc_remap_path_audit import (
    AuditError,
    audit_flags,
    extract_rustflags,
    scan_binary,
)

GOOD = [
    "--remap-path-prefix=/build/ws=/src",
    "--remap-path-prefix=/build/cargo=/cargo",
    "-Zremap-path-scope=all",
]


def audit(flags, **kw):
    kw.setdefault("workspace", "/build/ws")
    kw.setdefault("cargo_home", "/build/cargo")
    return audit_flags(flags, **kw)


class RustcRemapPathTests(unittest.TestCase):
    def test_good_flags_clean(self):
        self.assertEqual(audit(GOOD), [])

    def test_missing_cargo_home_remap_flagged(self):
        findings = audit([GOOD[0], GOOD[2]])
        self.assertEqual(len(findings), 1)
        self.assertIn("$CARGO_HOME", findings[0])

    def test_missing_workspace_remap_flagged(self):
        findings = audit([GOOD[1], GOOD[2]])
        self.assertEqual(len(findings), 1)
        self.assertIn("workspace", findings[0])

    def test_narrowed_scope_flagged_for_shipped(self):
        flags = GOOD[:2] + ["-Zremap-path-scope=debuginfo"]
        self.assertEqual(len(audit(flags)), 1)
        self.assertEqual(audit(flags, shipped=False), [])
        self.assertEqual(len(audit(GOOD[:2])), 1)  # scope absent

    def test_self_mapping_flagged(self):
        flags = ["--remap-path-prefix=/build/ws=/build/ws", GOOD[1], GOOD[2]]
        findings = audit(flags)
        self.assertEqual(len(findings), 1)
        self.assertIn("itself", findings[0])

    def test_apple_and_windows_linker_scrubbing(self):
        self.assertEqual(len(audit(GOOD, target="aarch64-apple-darwin")), 1)
        self.assertEqual(
            audit(
                GOOD + ["-C", "link-arg=-Wl,-oso_prefix,/build"],
                target="aarch64-apple-darwin",
            ),
            [],
        )
        self.assertEqual(len(audit(GOOD, target="x86_64-pc-windows-msvc")), 1)
        self.assertEqual(
            audit(
                GOOD + ["-C", "link-arg=/PDBALTPATH:%_PDB%"],
                target="x86_64-pc-windows-msvc",
            ),
            [],
        )

    def test_binary_scan_finds_leaks(self):
        data = b"\x7fELF/home/alice/proj/src/main.rs\x00/src/lib.rs\x00"
        findings = scan_binary(data)
        self.assertEqual(len(findings), 1)
        self.assertIn("/home/alice", findings[0])
        self.assertEqual(scan_binary(b"C:\\Users\\bob\\proj\x00") != [], True)
        self.assertEqual(scan_binary(b"/src/main.rs\x00"), [])
        self.assertEqual(scan_binary(data, allowed=(b"/home/alice",)), [])

    def test_config_extraction_and_malformed_prefix(self):
        cfg = (
            '[build]\nrustflags = ["-Zremap-path-scope=all",\n'
            '  "--remap-path-prefix=/a=/b"]\n'
        )
        self.assertEqual(
            extract_rustflags(cfg),
            ["-Zremap-path-scope=all", "--remap-path-prefix=/a=/b"],
        )
        with self.assertRaises(AuditError):
            audit(["--remap-path-prefix=/onlyone"])


if __name__ == "__main__":
    unittest.main()
