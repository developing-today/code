import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from turso_mode_conversion_plan import (
    import_name,
    plan_conversion,
    validate_method,
    validate_sequence,
)


class T(unittest.TestCase):
    def test_fork_refused(self):
        self.assertRaises(ValueError, validate_method, "fork")

    def test_rename_dump_refused(self):
        self.assertRaises(ValueError, validate_method, "rename")
        self.assertRaises(ValueError, validate_method, "dump")

    def test_import_basename(self):
        self.assertEqual(import_name("/x/y/newdb.db"), "newdb")

    def test_plan_order(self):
        p = plan_conversion("old", "new", "SQLite", "Turso", 10, 20)
        self.assertTrue(p["needed"])
        self.assertEqual(validate_sequence(p["steps"]), [])
        self.assertIn("--tursodb", p["steps"][2])

    def test_same_mode_noop(self):
        self.assertFalse(plan_conversion("a", "b", "Turso", "Turso")["needed"])

    def test_scratch_too_small(self):
        self.assertRaises(
            ValueError, plan_conversion, "a", "b", "SQLite", "Turso", 100, 50
        )

    def test_bad_type_and_same_name(self):
        self.assertRaises(ValueError, plan_conversion, "a", "b", "?", "Turso")
        self.assertRaises(ValueError, plan_conversion, "a", "a", "SQLite", "Turso")


if __name__ == "__main__":
    unittest.main()
