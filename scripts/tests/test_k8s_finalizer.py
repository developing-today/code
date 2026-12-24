"""Kubernetes finalizer lifecycle tests (#27467)."""
import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "k8s_finalizer.py"
spec = importlib.util.spec_from_file_location("k8s_finalizer", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class FinalizerTest(unittest.TestCase):
    def test_domain_qualified_validation(self):
        self.assertEqual(mod.validate_finalizer("example.com/cleanup"), [])
        self.assertEqual(mod.validate_finalizer("apps.example.com/a.b-c_d"), [])
        self.assertEqual(mod.validate_finalizer("kubernetes"), [])
        self.assertEqual(mod.validate_finalizer("foregroundDeletion"), [])
        self.assertTrue(mod.validate_finalizer("cleanup"))  # not qualified
        self.assertTrue(mod.validate_finalizer("example.com/" + "a" * 64))
        self.assertEqual(mod.validate_finalizer("example.com/" + "a" * 63), [])
        self.assertTrue(mod.validate_finalizer("-bad.example.com/x"))
        self.assertTrue(mod.validate_finalizer("example.com/-bad"))
        self.assertTrue(mod.validate_finalizer("a/b/c"))
        self.assertTrue(mod.validate_finalizer(""))

    def test_delete_202_and_timestamp_immutable(self):
        obj = mod.FinalizerObject(["example.com/cleanup"])
        status, stamp = obj.request_delete("2026-12-24T00:00:00Z")
        self.assertEqual((status, stamp), (202, "2026-12-24T00:00:00Z"))
        self.assertTrue(obj.terminating)
        self.assertFalse(obj.should_be_deleted)
        # Repeat delete: same stamp, never rewritten.
        status, stamp = obj.request_delete("2027-01-01T00:00:00Z")
        self.assertEqual((status, stamp), (202, "2026-12-24T00:00:00Z"))

    def test_delete_without_finalizers_is_immediate(self):
        obj = mod.FinalizerObject()
        self.assertEqual(obj.request_delete("2026-12-24T00:00:00Z"), (200, None))
        self.assertFalse(obj.terminating)

    def test_no_finalizers_while_terminating(self):
        obj = mod.FinalizerObject(["example.com/cleanup"])
        obj.request_delete("2026-12-24T00:00:00Z")
        with self.assertRaises(mod.FinalizerError):
            obj.add_finalizer("example.com/late")
        # Re-adding an existing one is still refused while Terminating.
        with self.assertRaises(mod.FinalizerError):
            obj.add_finalizer("example.com/cleanup")

    def test_idempotent_cleanup(self):
        obj = mod.FinalizerObject(["example.com/cleanup", "example.com/other"])
        obj.request_delete("2026-12-24T00:00:00Z")
        calls = []
        self.assertTrue(obj.run_cleanup(
            "example.com/cleanup", lambda: calls.append(1)))
        self.assertFalse(obj.run_cleanup(
            "example.com/cleanup", lambda: calls.append(1)))
        self.assertEqual(calls, [1])
        self.assertEqual(obj.finalizers, ["example.com/other"])
        self.assertFalse(obj.should_be_deleted)
        self.assertTrue(obj.remove_finalizer("example.com/other"))
        self.assertFalse(obj.remove_finalizer("example.com/other"))
        self.assertTrue(obj.should_be_deleted)

    def test_cleanup_failure_keeps_finalizer_for_retry(self):
        obj = mod.FinalizerObject(["example.com/cleanup"])
        obj.request_delete("2026-12-24T00:00:00Z")

        def boom():
            raise RuntimeError("external system down")

        with self.assertRaises(RuntimeError):
            obj.run_cleanup("example.com/cleanup", boom)
        self.assertEqual(obj.finalizers, ["example.com/cleanup"])
        self.assertTrue(obj.run_cleanup("example.com/cleanup", lambda: None))
        self.assertTrue(obj.should_be_deleted)

    def test_add_is_idempotent_before_delete(self):
        obj = mod.FinalizerObject()
        self.assertTrue(obj.add_finalizer("example.com/cleanup"))
        self.assertFalse(obj.add_finalizer("example.com/cleanup"))
        self.assertEqual(obj.finalizers, ["example.com/cleanup"])


if __name__ == "__main__":
    unittest.main()
