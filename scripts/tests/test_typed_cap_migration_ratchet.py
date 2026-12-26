import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from typed_cap_migration_ratchet import check_migration

REG = ["net", "fs", "gpu"]
BASE = {
    "preflight": {"typed": True, "caps": ["net"]},
    "legacy": {"typed": False, "caps": ["net", "fs"]},
}


class T(unittest.TestCase):
    def test_unchanged_clean(self):
        self.assertEqual(check_migration(BASE, BASE, REG), ([], []))

    def test_migration_is_shrink(self):
        cur = {
            "preflight": {"typed": True, "caps": ["net"]},
            "legacy": {"typed": True, "caps": ["net"]},
        }
        f, s = check_migration(BASE, cur, REG)
        self.assertEqual(f, [])
        self.assertEqual(s, ["migrated-to-typed:legacy"])

    def test_new_stringly_named(self):
        cur = dict(BASE, fresh={"typed": False, "caps": ["net"]})
        f, _ = check_migration(BASE, cur, REG)
        self.assertIn("new-stringly-module:fresh", f)

    def test_total_grew(self):
        cur = dict(BASE, fresh={"typed": False, "caps": []})
        f, _ = check_migration(BASE, cur, REG)
        self.assertIn("stringly-total-grew:1->2", f)

    def test_unknown_cap_named(self):
        cur = {"legacy": {"typed": False, "caps": ["nett"]}}
        f, _ = check_migration(BASE, cur, REG)
        self.assertIn("unknown-cap:legacy:nett", f)

    def test_duplicate_caps(self):
        cur = {"legacy": {"typed": False, "caps": ["net", "net"]}}
        f, _ = check_migration(BASE, cur, REG)
        self.assertIn("duplicate-caps:legacy", f)

    def test_typed_but_raw(self):
        cur = {"preflight": {"typed": True, "caps": ["net"], "raw_names": ["net"]}}
        f, _ = check_migration(BASE, cur, REG)
        self.assertIn("typed-but-raw-names:preflight", f)

    def test_empty_registry_fails_closed(self):
        f, _ = check_migration(BASE, BASE, [])
        self.assertEqual(f, ["empty-registry"])


if __name__ == "__main__":
    unittest.main()
