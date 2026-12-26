import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from fleet_ca_reconcile_guard import check


def good():
    return {
        "baseline_verified": True,
        "conflict_policy": "preserve",
        "removals": [
            {
                "id": "a",
                "verified": True,
                "tombstone": "zz.delete.2026-12-24",
                "mirrored": True,
            }
        ],
        "journal_append_only": True,
        "production": True,
        "backup_done": True,
        "plan_reviewed": True,
        "approved": True,
    }


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check(good()), [])

    def test_baseline(self):
        g = good()
        g["baseline_verified"] = False
        self.assertTrue(check(g))

    def test_timestamp_wins(self):
        g = good()
        g["conflict_policy"] = "newest"
        self.assertTrue(check(g))

    def test_absence(self):
        g = good()
        g["absence_is_deletion"] = True
        self.assertTrue(check(g))

    def test_unverified_removal(self):
        g = good()
        g["removals"][0]["verified"] = False
        self.assertTrue(check(g))

    def test_no_tombstone(self):
        g = good()
        g["removals"][0]["tombstone"] = "gone"
        self.assertTrue(check(g))

    def test_physical(self):
        g = good()
        g["removals"][0]["physical_delete"] = True
        self.assertTrue(check(g))

    def test_production_gate(self):
        g = good()
        g["approved"] = False
        self.assertTrue(check(g))


if __name__ == "__main__":
    unittest.main()
