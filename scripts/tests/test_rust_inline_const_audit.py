"""Inline-const audit tests (#26949)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rust_inline_const_audit.py"
spec = importlib.util.spec_from_file_location("rust_inline_const_audit", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class RustInlineConstAuditTest(unittest.TestCase):
    def test_parse_msrv(self):
        self.assertEqual(
            mod.parse_msrv('[package]\nrust-version = "1.85"\n'), (1, 85, 0)
        )
        self.assertEqual(mod.parse_msrv('rust-version = "1.79.0"\n'), (1, 79, 0))
        self.assertIsNone(mod.parse_msrv('[package]\nname = "x"\n'))

    def test_type_assert_convert_when_msrv_new_enough(self):
        src = "fn f() { assert!(core::mem::size_of::<u64>() == 8); }\n"
        sites = mod.audit_source("a.rs", src, (1, 85, 0))
        self.assertEqual(len(sites), 1)
        self.assertEqual(sites[0].kind, "type-assert")
        self.assertEqual(sites[0].disposition, "convert")

    def test_type_assert_declined_below_msrv(self):
        src = "fn f() { assert!(core::mem::align_of::<u64>() == 8); }\n"
        sites = mod.audit_source("a.rs", src, (1, 75, 0))
        self.assertEqual(sites[0].disposition, "decline")
        self.assertIn("1.79", sites[0].reason)

    def test_runtime_assert_not_a_candidate(self):
        src = "fn f(v: &[u8]) { assert!(v.len() == core::mem::size_of::<u64>()); }\n"
        sites = mod.audit_source("a.rs", src, (1, 85, 0))
        self.assertEqual(sites[0].disposition, "decline")
        self.assertIn("runtime", sites[0].reason)

    def test_plain_runtime_assert_ignored(self):
        src = "fn f(x: i32) { assert!(x > 0); }\n"
        self.assertEqual(mod.audit_source("a.rs", src, (1, 85, 0)), [])

    def test_array_repeat_none_candidate(self):
        src = "fn g() -> [Option<String>; 4] { [None; 4] }\n"
        sites = mod.audit_source("a.rs", src, (1, 85, 0))
        self.assertEqual(len(sites), 1)
        self.assertEqual(sites[0].kind, "array-repeat")
        self.assertEqual(sites[0].disposition, "convert")

    def test_already_inline_const_not_flagged(self):
        src = (
            "const X: () = const { assert!(core::mem::size_of::<u64>() == 8) };\n"
            "fn g() -> [Option<String>; 4] { [const { None }; 4] }\n"
        )
        self.assertEqual(mod.audit_source("a.rs", src, (1, 85, 0)), [])
        self.assertGreaterEqual(mod.count_inline_const(src), 1)

    def test_no_msrv_declines_with_reason(self):
        src = "fn g() -> [Option<u8>; 2] { [None; 2] }\n"
        sites = mod.audit_source("a.rs", src, None)
        self.assertEqual(sites[0].disposition, "decline")
        self.assertIn("unconfirmed", sites[0].reason)


if __name__ == "__main__":
    unittest.main()
