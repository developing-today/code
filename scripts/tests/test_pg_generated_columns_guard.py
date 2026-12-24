import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pg_generated_columns_guard import GeneratedColumn, validate

class T(unittest.TestCase):
    def test_sound_stored_indexed(self):
        self.assertEqual(validate([
            GeneratedColumn("total", indexed=True),
            GeneratedColumn("slug", kind="virtual"),
        ]), [])
    def test_virtual_cannot_back_index_pk_fk(self):
        self.assertTrue(validate([GeneratedColumn(
            "v", kind="virtual", indexed=True)]))
        self.assertTrue(validate([GeneratedColumn(
            "v", kind="virtual", in_primary_key=True)]))
        self.assertTrue(validate([GeneratedColumn(
            "v", kind="virtual", in_foreign_key=True)]))
    def test_immutable_required(self):
        self.assertTrue(validate([GeneratedColumn(
            "x", expression_immutable=False)]))
    def test_no_subquery(self):
        self.assertTrue(validate([GeneratedColumn(
            "x", uses_subquery=True)]))
    def test_no_generated_or_self_reference(self):
        self.assertTrue(validate([GeneratedColumn(
            "x", references_generated=True)]))
        self.assertTrue(validate([GeneratedColumn(
            "x", references_self=True)]))
    def test_no_default_or_identity(self):
        self.assertTrue(validate([GeneratedColumn(
            "x", has_default=True)]))
        self.assertTrue(validate([GeneratedColumn(
            "x", is_identity=True)]))
    def test_trigger_cannot_assign(self):
        self.assertTrue(validate([GeneratedColumn(
            "x", trigger_assigns=True)]))
    def test_bad_kind_and_duplicate(self):
        self.assertTrue(validate([GeneratedColumn("x", kind="cached")]))
        self.assertTrue(validate([GeneratedColumn("x"),
                                  GeneratedColumn("x")]))
if __name__ == "__main__":
    unittest.main()
