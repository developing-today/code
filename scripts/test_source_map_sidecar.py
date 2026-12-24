import sys, unittest

sys.path.insert(0, "scripts")
from source_map_sidecar import Sidecar, resolve


def sc():
    return Sidecar("cid-1", {"hero": ("src/hero.roc", 12, 3)})


class T(unittest.TestCase):
    def test_anchor_served_on_exact_match(self):
        self.assertEqual(
            resolve(sc(), "cid-1", "hero"), ("anchor", ("src/hero.roc", 12, 3))
        )

    def test_stale_sidecar_degrades(self):
        self.assertEqual(resolve(sc(), "cid-2", "hero"), ("inspectable", "hero"))

    def test_missing_sidecar_degrades(self):
        self.assertEqual(resolve(None, "cid-1", "hero"), ("inspectable", "hero"))

    def test_unknown_semantic_id_degrades(self):
        self.assertEqual(resolve(sc(), "cid-1", "nope"), ("inspectable", "nope"))

    def test_no_path_ever_inferred(self):
        kind, val = resolve(sc(), "cid-2", "src/hero.roc")
        self.assertEqual(kind, "inspectable")
        self.assertEqual(val, "src/hero.roc")

    def test_validate_bad_paths(self):
        bad = Sidecar("cid", {"a": ("/abs/x", 1, 1), "b": ("../x", 1, 1)})
        self.assertEqual(len(bad.validate()), 2)

    def test_validate_bad_position(self):
        self.assertTrue(Sidecar("cid", {"a": ("x.roc", 0, 1)}).validate())

    def test_invalid_sidecar_not_served(self):
        bad = Sidecar("cid-1", {"hero": ("/abs", 1, 1)})
        self.assertEqual(resolve(bad, "cid-1", "hero"), ("inspectable", "hero"))


if __name__ == "__main__":
    unittest.main()
