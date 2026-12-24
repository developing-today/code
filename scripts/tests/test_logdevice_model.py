import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from logdevice_model import epoch_transition, place_copyset, lng_advance

N = [
    {"name": "n1", "domain": "d1"},
    {"name": "n2", "domain": "d1"},
    {"name": "n3", "domain": "d2"},
    {"name": "n4", "domain": "d3"},
]


class T(unittest.TestCase):
    def test_epoch_forward_sealed(self):
        self.assertTrue(
            epoch_transition(current=3, proposed=4, old_epoch_sealed=True)[0]
        )

    def test_epoch_unsealed_blocked(self):
        self.assertFalse(
            epoch_transition(current=3, proposed=4, old_epoch_sealed=False)[0]
        )

    def test_epoch_never_backwards(self):
        self.assertFalse(
            epoch_transition(current=3, proposed=3, old_epoch_sealed=True)[0]
        )

    def test_copyset_distinct_domains(self):
        c, w = place_copyset(N, copies=3)
        self.assertEqual((c, w), (["n1", "n3", "n4"], 1))

    def test_blacklist_never_chosen_graylist_wave2(self):
        c, w = place_copyset(N, copies=3, graylist=["n4"], blacklist=["n3"])
        self.assertEqual(w, 0) if c is None else self.assertNotIn("n3", c)
        c2, w2 = place_copyset(N, copies=2, graylist=["n3"], blacklist=["n4"])
        self.assertEqual((c2, w2), (["n1", "n3"], 2))

    def test_graylist_last_resort(self):
        c, w = place_copyset(N, copies=3, graylist=["n4"])
        self.assertEqual((c, w), (["n1", "n3", "n4"], 2))
        c, w = place_copyset(N, copies=3, graylist=["n3", "n4"])
        self.assertEqual(w, 2)

    def test_lng_contiguous_only(self):
        self.assertEqual(lng_advance(lng=10, stored={11, 12, 14}, hole=None), 12)
        self.assertEqual(lng_advance(lng=10, stored={11, 12, 13}, hole=12), 11)


if __name__ == "__main__":
    unittest.main()
