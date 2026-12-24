import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import push_registry_d1_move_guard as m


class T(unittest.TestCase):
    def good(self):
        return {
            "done": m.STAGES[:5],
            "tables": ["push_endpoints"],
            "counts_match": True,
            "hashes_match": True,
            "flip_is_config_change": True,
        }

    def test_good(self):
        self.assertEqual(m.check_move(self.good()), [])

    def test_skip_stage(self):
        s = self.good()
        s["done"] = ["enumerated", "copied"]
        self.assertTrue(m.check_move(s))

    def test_missing_table(self):
        s = self.good()
        s["tables"] = []
        self.assertTrue(any("push_endpoints" in f for f in m.check_move(s)))

    def test_counts(self):
        s = self.good()
        s["counts_match"] = False
        self.assertTrue(m.check_move(s))

    def test_hashes(self):
        s = self.good()
        s["hashes_match"] = False
        self.assertTrue(m.check_move(s))

    def test_flip_no_rollback(self):
        s = self.good()
        s["done"] = m.STAGES[:4] + ["refreshed_at_flip", "flipped"]
        self.assertTrue(m.check_move(s))

    def test_retire_early(self):
        s = self.good()
        s["done"] = m.STAGES[:7] + ["turso_retired"]
        s["live_lookup_ok"] = s["live_test_send_ok"] = True
        self.assertTrue(any("retired before" in f for f in m.check_move(s)))

    def test_live_needs_send(self):
        s = self.good()
        s["done"] = m.STAGES[:8]
        s["live_lookup_ok"] = True
        self.assertTrue(any("test send" in f for f in m.check_move(s)))


if __name__ == "__main__":
    unittest.main()
