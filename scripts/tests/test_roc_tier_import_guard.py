import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from roc_tier_import_guard import check_imports


class TierImportTests(unittest.TestCase):
    def test_downward_imports_ok(self):
        graph = {
            "a": ("host", ["b"]),
            "b": ("pure", ["c"]),
            "c": ("zero-dependency", []),
        }
        self.assertEqual(check_imports(graph), [])

    def test_equal_tier_ok(self):
        graph = {"a": ("pure", ["b"]), "b": ("pure", [])}
        self.assertEqual(check_imports(graph), [])

    def test_direct_violation(self):
        graph = {"a": ("pure", ["b"]), "b": ("host", [])}
        self.assertEqual(check_imports(graph), ["tier-violation:a->b"])

    def test_transitive_violation_names_path(self):
        graph = {"a": ("pure", ["b"]), "b": ("pure", ["c"]), "c": ("platform", [])}
        self.assertEqual(
            check_imports(graph), ["tier-violation:a->b->c", "tier-violation:b->c"]
        )

    def test_unknown_tier_fails_closed(self):
        graph = {"a": ("experimental", [])}
        self.assertEqual(check_imports(graph), ["unknown-tier:a:experimental"])

    def test_unknown_import_named(self):
        graph = {"a": ("pure", ["ghost"])}
        self.assertEqual(check_imports(graph), ["unknown-import:a->ghost"])

    def test_cycle_named_not_hung(self):
        graph = {"a": ("pure", ["b"]), "b": ("pure", ["a"])}
        self.assertEqual(check_imports(graph), ["import-cycle:a->b->a"])

    def test_self_import_cycle(self):
        graph = {"a": ("pure", ["a"])}
        self.assertEqual(check_imports(graph), ["import-cycle:a->a"])


if __name__ == "__main__":
    unittest.main()
