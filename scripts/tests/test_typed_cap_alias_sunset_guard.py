import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from typed_cap_alias_sunset_guard import check_aliases

ALIASES = {"network": {"target": "net", "sunset_day": 200, "owner": "felix"}}
PROFILES = {"app": {"typed": True, "caps": ["net"]}}


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(check_aliases(ALIASES, ["net"], PROFILES, 100), [])

    def test_expired_named(self):
        self.assertIn(
            "expired-alias:network", check_aliases(ALIASES, ["net"], PROFILES, 300)
        )

    def test_missing_owner_sunset(self):
        a = {"network": {"target": "net"}}
        f = check_aliases(a, ["net"], PROFILES, 100)
        self.assertIn("alias-missing-owner:network", f)
        self.assertIn("alias-missing-sunset:network", f)

    def test_alias_to_unknown(self):
        a = {"network": {"target": "nett", "sunset_day": 200, "owner": "f"}}
        self.assertIn(
            "alias-to-unknown:network:nett", check_aliases(a, ["net"], PROFILES, 100)
        )

    def test_alias_cycle(self):
        a = {
            "x": {"target": "y", "sunset_day": 200, "owner": "f"},
            "y": {"target": "x", "sunset_day": 200, "owner": "f"},
        }
        f = check_aliases(a, ["net"], PROFILES, 100)
        self.assertTrue(any(s.startswith("alias-cycle:") for s in f), f)

    def test_alias_shadows_cap(self):
        a = {"net": {"target": "net", "sunset_day": 200, "owner": "f"}}
        self.assertIn("alias-shadows-cap:net", check_aliases(a, ["net"], PROFILES, 100))

    def test_raw_alias_in_typed_only(self):
        typed = {"app": {"typed": True, "caps": ["network"]}}
        self.assertIn(
            "raw-alias-in-typed-profile:app:network",
            check_aliases(ALIASES, ["net"], typed, 100),
        )
        untyped = {"app": {"typed": False, "caps": ["network"]}}
        self.assertEqual(check_aliases(ALIASES, ["net"], untyped, 100), [])

    def test_unknown_duplicate_empty_registry(self):
        p = {"app": {"typed": True, "caps": ["bogus", "bogus"]}}
        f = check_aliases(ALIASES, ["net"], p, 100)
        self.assertIn("unknown-cap:app:bogus", f)
        self.assertIn("duplicate-caps:app", f)
        self.assertEqual(check_aliases(ALIASES, [], PROFILES, 100), ["empty-registry"])


if __name__ == "__main__":
    unittest.main()
