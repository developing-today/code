"""Rust namespace resolution spec tests (#27465)."""
import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rust_namespace_spec.py"
spec = importlib.util.spec_from_file_location("rust_namespace_spec", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class SimultaneousBindingsTest(unittest.TestCase):
    def test_same_spelling_type_and_value(self):
        scope = mod.Scope()
        scope.declare("Thing", "type", origin="struct")
        scope.declare("Thing", "value", origin="constructor")
        self.assertEqual(scope.lookup("Thing", "type"), "struct")
        self.assertEqual(scope.lookup("Thing", "value"), "constructor")

    def test_duplicate_same_namespace_rejected(self):
        scope = mod.Scope()
        scope.declare("Thing", "type")
        with self.assertRaises(mod.NamespaceError):
            scope.declare("Thing", "type")

    def test_bang_and_attribute_macro_isolation(self):
        scope = mod.Scope()
        scope.declare("trace", "macro_bang", origin="macro_rules")
        scope.declare("trace", "macro_attr", origin="proc-macro")
        self.assertEqual(scope.lookup("trace", "macro_bang"),
                         "macro_rules")
        self.assertEqual(scope.lookup("trace", "macro_attr"),
                         "proc-macro")
        self.assertIsNone(scope.lookup("trace", "value"))

    def test_lifetime_and_label_distinct(self):
        scope = mod.Scope()
        scope.declare("'a", "lifetime")
        scope.declare("a", "label")
        self.assertEqual(sorted(scope.bound_namespaces("a")),
                         ["label", "lifetime"])
        self.assertIsNone(scope.lookup("a", "type"))


class ImportTest(unittest.TestCase):
    def test_multi_namespace_use_import(self):
        scope = mod.Scope()
        scope.use_import("Serialize", ["type", "macro_attr"],
                         origin="serde")
        self.assertEqual(scope.lookup("Serialize", "type"), "serde")
        self.assertEqual(scope.lookup("Serialize", "macro_attr"), "serde")
        self.assertIsNone(scope.lookup("Serialize", "value"))

    def test_import_conflict_in_one_namespace(self):
        scope = mod.Scope()
        scope.declare("Serialize", "type")
        with self.assertRaises(mod.NamespaceError):
            scope.use_import("Serialize", ["type", "macro_attr"])

    def test_parent_scope_lookup_and_shadowing(self):
        parent = mod.Scope()
        parent.declare("x", "value", origin="outer")
        child = mod.Scope(parent=parent)
        self.assertEqual(child.lookup("x", "value"), "outer")
        child.declare("x", "value", origin="inner")
        self.assertEqual(child.lookup("x", "value"), "inner")
        self.assertEqual(parent.lookup("x", "value"), "outer")

    def test_check_program_collects_errors(self):
        errors = mod.check_program([
            ("A", "type"), ("A", "value"), ("A", "type"),
            ("m", "macro_bang"), ("m", "macro_attr")])
        self.assertEqual(len(errors), 1)
        self.assertIn("#27465", errors[0])

    def test_unknown_namespace_rejected(self):
        with self.assertRaises(mod.NamespaceError):
            mod.Scope().declare("x", "module")


if __name__ == "__main__":
    unittest.main()
