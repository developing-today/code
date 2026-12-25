"""FFI unwinding audit tests (#26942)."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "ffi_unwind_audit.py"
spec = importlib.util.spec_from_file_location("ffi_unwind_audit", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

P = Path("pkgs/x/src/lib.rs")


class FfiUnwindAuditTest(unittest.TestCase):
    def test_unguarded_c_definition_flagged(self):
        sites = mod.audit_source(
            P,
            """
            pub extern "C" fn on_event(code: i32) {
                let v = lookup(code).unwrap();
                store(v);
            }
        """,
        )
        self.assertEqual(len(sites), 1)
        self.assertEqual(sites[0]["kind"], "definition")
        self.assertTrue(sites[0]["unguarded"])

    def test_catch_unwind_guards_definition(self):
        sites = mod.audit_source(
            P,
            """
            pub extern "C" fn on_event(code: i32) {
                let _ = std::panic::catch_unwind(|| {
                    lookup(code).unwrap()
                });
            }
        """,
        )
        self.assertFalse(sites[0]["unguarded"])

    def test_panic_free_definition_not_flagged(self):
        sites = mod.audit_source(
            P,
            """
            pub unsafe extern "C" fn add(a: i32, b: i32) -> i32 {
                a.wrapping_add(b)
            }
        """,
        )
        self.assertFalse(sites[0]["unguarded"])

    def test_c_unwind_definition_not_flagged(self):
        sites = mod.audit_source(
            P,
            """
            pub extern "C-unwind" fn on_event() {
                panic!("boom");
            }
        """,
        )
        self.assertEqual(sites[0]["abi"], "C-unwind")
        self.assertFalse(sites[0]["unguarded"])

    def test_extern_block_declarations_classified(self):
        sites = mod.audit_source(
            P,
            """
            extern "C" {
                fn puts(s: *const u8) -> i32;
                fn free(p: *mut u8);
            }
            unsafe extern "C-unwind" {
                fn may_unwind();
            }
        """,
        )
        kinds = [(s["kind"], s["abi"], s["name"]) for s in sites]
        self.assertIn(("declaration", "C", "puts"), kinds)
        self.assertIn(("declaration", "C", "free"), kinds)
        self.assertIn(("declaration", "C-unwind", "may_unwind"), kinds)

    def test_callback_fn_pointer_type_classified(self):
        sites = mod.audit_source(
            P,
            """
            type Callback = extern "C" fn(i32) -> i32;
        """,
        )
        self.assertEqual(len(sites), 1)
        self.assertEqual(sites[0]["kind"], "callback-type")

    def test_commented_out_site_ignored(self):
        sites = mod.audit_source(
            P,
            """
            // pub extern "C" fn ghost() { panic!("x"); }
        """,
        )
        self.assertEqual(sites, [])


if __name__ == "__main__":
    unittest.main()
