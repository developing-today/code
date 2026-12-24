"""Cargo -sys linker directive audit tests (#26939)."""
import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "sys_crate_link_audit.py"
spec = importlib.util.spec_from_file_location(
    "sys_crate_link_audit", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class SysCrateLinkAuditTest(unittest.TestCase):
    def test_sys_deps_parsed(self):
        deps = mod.parse_sys_deps("""
            [dependencies]
            openssl-sys = "0.9"
            serde = "1"
            libsqlite3-sys = { version = "0.28" }
            [target.'cfg(windows)'.dependencies]
            windows-sys.workspace = true
        """)
        self.assertEqual(
            deps, ["libsqlite3-sys", "openssl-sys", "windows-sys"])

    def test_link_directives_parsed(self):
        found = mod.parse_link_directives('''
            fn main() {
                println!("cargo:rustc-link-lib=static=ssl");
                println!("cargo:rustc-link-search=native=/opt/lib");
                println!("cargo:rerun-if-changed=build.rs");
            }
        ''')
        self.assertEqual(found, [
            ("rustc-link-lib", "static=ssl"),
            ("rustc-link-search", "native=/opt/lib"),
        ])

    def test_duplicates_found(self):
        directives = [
            ("rustc-link-lib", "ssl"),
            ("rustc-link-lib", "crypto"),
            ("rustc-link-lib", "ssl"),
        ]
        self.assertEqual(mod.find_duplicates(directives),
                         [("rustc-link-lib", "ssl")])

    def test_no_duplicates(self):
        self.assertEqual(mod.find_duplicates(
            [("rustc-link-lib", "ssl")]), [])

    def test_unqualified_link_lib_flagged(self):
        directives = [
            ("rustc-link-lib", "ssl"),
            ("rustc-link-lib", "static=crypto"),
            ("rustc-link-lib", "dylib=z"),
            ("rustc-link-search", "native=/opt/lib"),
        ]
        self.assertEqual(mod.unqualified_link_libs(directives), ["ssl"])

    def test_framework_and_verbatim_qualified(self):
        directives = [
            ("rustc-link-lib", "framework=Security"),
            ("rustc-link-lib", "verbatim=libfoo.a"),
        ]
        self.assertEqual(mod.unqualified_link_libs(directives), [])


if __name__ == "__main__":
    unittest.main()
