import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rust_interior_mutability_audit import audit_source, verdict


class T(unittest.TestCase):
    def kinds(self, s):
        return [f["kind"] for f in audit_source(s)]

    def test_copy_scalar_is_cell_candidate(self):
        self.assertIn("cell_candidate", self.kinds("x: RefCell<bool>"))

    def test_option_slot_is_cell_candidate(self):
        self.assertIn("cell_candidate", self.kinds("x: RefCell<Option<T>>"))

    def test_heap_keeps_refcell(self):
        self.assertIn("keep_refcell", self.kinds("x: RefCell<String>"))
        self.assertNotIn("cell_candidate", self.kinds("x: RefCell<Vec<u8>>"))

    def test_cell_is_clean(self):
        self.assertEqual(verdict(audit_source("x: Cell<u64>")), "clean")

    def test_reentrant_risk(self):
        src = "let mut g = self.x.borrow_mut();\nself.callback();\n"
        self.assertIn("reentrant_borrow_risk", self.kinds(src))

    def test_drop_before_callback_ok(self):
        src = "let mut g = self.x.borrow_mut();\ndrop(g);\nself.callback();\n"
        self.assertNotIn("reentrant_borrow_risk", self.kinds(src))

    def test_unsafe_cell_needs_safety(self):
        self.assertIn("unsafe_cell_undocumented", self.kinds("x: UnsafeCell<u8>"))
        self.assertNotIn(
            "unsafe_cell_undocumented",
            self.kinds("// SAFETY: single thread\nx: UnsafeCell<u8>"),
        )

    def test_verdict_action(self):
        self.assertEqual(verdict(audit_source("x: RefCell<usize>")), "action")


if __name__ == "__main__":
    unittest.main()
