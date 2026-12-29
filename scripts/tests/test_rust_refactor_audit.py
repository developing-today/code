import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rust_refactor_audit import scan_text, scan_tree


class ScanTextTests(unittest.TestCase):
    def test_detects_cfg_if(self):
        hits = scan_text('cfg_if! { if #[cfg(feature = "ssr")] { } }')
        self.assertEqual([h[0] for h in hits], ["cfg_if"])

    def test_cfg_select_is_clean(self):
        self.assertEqual(scan_text('cfg_select! { feature = "ssr" => {} _ => {} }'), [])

    def test_detects_manual_cstr(self):
        hits = scan_text('let c = CStr::from_bytes_with_nul(b"hi\\0").unwrap();')
        self.assertEqual([h[0] for h in hits], ["manual_cstr"])
        hits = scan_text('let c = CString::new("hi").unwrap();')
        self.assertEqual([h[0] for h in hits], ["manual_cstr"])

    def test_runtime_cstring_is_not_a_candidate(self):
        self.assertEqual(
            scan_text("let c = CString::new(path.as_os_str().as_bytes());"), []
        )

    def test_detects_crate_limit_attrs(self):
        hits = scan_text(
            '#![recursion_limit = "256"]\n#![type_length_limit = "2097152"]'
        )
        self.assertEqual([h[0] for h in hits], ["crate_limit_attr", "crate_limit_attr"])

    def test_limit_method_names_are_clean(self):
        self.assertEqual(scan_text("builder.recursion_limit(RECURSION_LIMIT)"), [])


class ScanTreeTests(unittest.TestCase):
    def test_skips_doc_and_target(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            (root / "src").mkdir()
            (root / "src" / "lib.rs").write_text("cfg_if! { if #[cfg(unix)] {} }")
            (root / "doc").mkdir()
            (root / "doc" / "x.rs").write_text("cfg_if! { if #[cfg(unix)] {} }")
            (root / "target").mkdir()
            (root / "target" / "y.rs").write_text("cfg_if! { if #[cfg(unix)] {} }")
            results = scan_tree(root)
            self.assertEqual(len(results), 1)
            self.assertEqual(results[0][1], "src/lib.rs")


if __name__ == "__main__":
    unittest.main()
