"""Cargo requirement expansion tests (#27145). Oracle: The Cargo Book."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "cargo_semver_req.py"
spec = importlib.util.spec_from_file_location("cargo_semver_req", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class CaretTest(unittest.TestCase):
    def test_left_most_non_zero(self):
        self.assertEqual(mod.expand_requirement("^1.2.3"), ((1, 2, 3), (2, 0, 0)))
        self.assertEqual(mod.expand_requirement("^0.2.3"), ((0, 2, 3), (0, 3, 0)))
        self.assertEqual(mod.expand_requirement("^0.0.3"), ((0, 0, 3), (0, 0, 4)))

    def test_partial_and_bare(self):
        self.assertEqual(mod.expand_requirement("1.2"), ((1, 2, 0), (2, 0, 0)))
        self.assertEqual(mod.expand_requirement("^1"), ((1, 0, 0), (2, 0, 0)))
        self.assertEqual(mod.expand_requirement("^0"), ((0, 0, 0), (1, 0, 0)))
        self.assertEqual(mod.expand_requirement("^0.0"), ((0, 0, 0), (0, 1, 0)))
        self.assertEqual(mod.expand_requirement("^0.0.0"), ((0, 0, 0), (0, 0, 1)))

    def test_satisfies_boundaries(self):
        self.assertTrue(mod.satisfies("^0.2.3", "0.2.9"))
        self.assertFalse(mod.satisfies("^0.2.3", "0.3.0"))
        self.assertFalse(mod.satisfies("^0.0.3", "0.0.4"))
        self.assertFalse(mod.satisfies("^1.2.3", "1.2.2"))


class TildeWildcardExactTest(unittest.TestCase):
    def test_tilde(self):
        self.assertEqual(mod.expand_requirement("~1.2.3"), ((1, 2, 3), (1, 3, 0)))
        self.assertEqual(mod.expand_requirement("~1.2"), ((1, 2, 0), (1, 3, 0)))
        self.assertEqual(mod.expand_requirement("~1"), ((1, 0, 0), (2, 0, 0)))
        self.assertTrue(mod.satisfies("~1.2", "1.2.9"))
        self.assertFalse(mod.satisfies("~1.2", "1.3.0"))

    def test_wildcard_and_exact(self):
        self.assertEqual(mod.expand_requirement("*"), ((0, 0, 0), None))
        self.assertEqual(mod.expand_requirement("1.*"), ((1, 0, 0), (2, 0, 0)))
        self.assertEqual(mod.expand_requirement("1.2.*"), ((1, 2, 0), (1, 3, 0)))
        self.assertTrue(mod.satisfies("=1.2.3", "1.2.3"))
        self.assertFalse(mod.satisfies("=1.2.3", "1.2.4"))

    def test_rejects(self):
        for bad in ("", ">=1.2", "^1.2, <1.5", "^1.2.3.4", "=1.2", "1.2.3.*"):
            with self.assertRaises(ValueError, msg=bad):
                mod.expand_requirement(bad)


class DependencyTableTest(unittest.TestCase):
    def test_strict_separation(self):
        tables = mod.dependency_tables(
            {
                "dependencies": {"serde": "1"},
                "build-dependencies": {"cc": "1"},
                "dev-dependencies": {"criterion": "0.5"},
                "package": {"name": "x"},
            }
        )
        self.assertEqual(tables["dependencies"], frozenset({"serde"}))
        self.assertNotIn("criterion", tables["dependencies"])
        self.assertNotIn("serde", tables["dev-dependencies"])

    def test_unknown_table_rejected(self):
        with self.assertRaises(ValueError):
            mod.dependency_tables({"target-dependencies": {"x": "1"}})
