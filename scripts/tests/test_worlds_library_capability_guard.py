import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from worlds_library_capability_guard import check

good = {
    "stage": "v2",
    "requested_capabilities": ["net"],
    "discovered_capabilities": ["net"],
    "ceilings": {"ticks": 1, "sessions": 1, "gas": 1, "disk": 1},
    "license": "MIT",
    "negative_tests": True,
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check(good), [])

    def test_bad_stage(self):
        g = dict(good, stage="v9")
        self.assertTrue(check(g))

    def test_missing_listing(self):
        g = dict(good)
        del g["discovered_capabilities"]
        self.assertTrue(check(g))

    def test_excess_caps(self):
        g = dict(good, discovered_capabilities=["net", "fs"])
        self.assertTrue(check(g))

    def test_missing_ceiling(self):
        g = dict(good, ceilings={"ticks": 1})
        self.assertTrue(check(g))

    def test_bad_license(self):
        g = dict(good, license="GPL-3.0")
        self.assertTrue(check(g))

    def test_cap_change(self):
        g = dict(good, capability_change=True)
        self.assertTrue(check(g))

    def test_v3_no_budgets(self):
        g = dict(good, stage="v3")
        self.assertTrue(check(g))


if __name__ == "__main__":
    unittest.main()
