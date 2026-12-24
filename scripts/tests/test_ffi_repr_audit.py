import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from ffi_repr_audit import BAD, GOOD, audit_source  # noqa: E402


class TestAudit(unittest.TestCase):
    def test_good_source_clean(self):
        result = audit_source(GOOD)
        self.assertEqual(result["errors"], [], result)
        self.assertIn("Point", result["boundary_types"])
        self.assertIn("Handle", result["boundary_types"])

    def test_missing_repr_flagged(self):
        result = audit_source(BAD)
        self.assertTrue(any("Point" in e and "repr(C)" in e
                            for e in result["errors"]), result)

    def test_transmute_flagged(self):
        result = audit_source(BAD)
        self.assertTrue(any("transmute" in e for e in result["errors"]))

    def test_justified_transmute_allowed(self):
        src = ("fn g(v: i32) { let _e = unsafe { transmute(v) }; "
               "// ffi-audit: justified same-layout newtype }\n")
        self.assertEqual(audit_source(src)["errors"], [])

    def test_packed_field_reference_flagged(self):
        result = audit_source(BAD)
        self.assertEqual(result["packed_types"], ["Wire"])
        self.assertTrue(any("packed" in e for e in result["errors"]),
                        result)

    def test_packed_copy_and_addr_of_allowed(self):
        src = """
#[repr(packed)]
pub struct Wire { pub len: u32 }
fn f(w: &Wire) -> u32 { let v = w.len; v }
fn g(w: &Wire) -> u32 { unsafe { core::ptr::addr_of!(w.len).read_unaligned() } }
"""
        self.assertEqual(audit_source(src)["errors"], [])

    def test_unresolved_boundary_type_listed(self):
        src = 'extern "C" { fn f(x: *mut External) -> i32; }\n'
        result = audit_source(src)
        self.assertEqual(result["unresolved"], ["External"])
        self.assertEqual(result["errors"], [])

    def test_repr_c_enum_and_union_ok(self):
        src = """
#[repr(C)]
pub enum Mode { A, B }
#[repr(C)]
pub union Word { pub i: i32, pub f: f32 }
extern "C" fn f(m: Mode, w: Word) {}
"""
        self.assertEqual(audit_source(src)["errors"], [])

    def test_primitives_exempt(self):
        src = 'extern "C" fn f(a: i32, b: *mut u8) -> bool { true }\n'
        result = audit_source(src)
        self.assertEqual(result["errors"], [])
        self.assertEqual(result["unresolved"], [])


if __name__ == "__main__":
    unittest.main()
