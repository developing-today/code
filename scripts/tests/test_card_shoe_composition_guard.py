import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from card_shoe_composition_guard import check_shoe, _STANDARD

SHOE = sorted(_STANDARD) * 2


class T(unittest.TestCase):
    def test_good_clean(self):
        self.assertEqual(check_shoe(SHOE, 2, cut_from_back=52), [])

    def test_multiplicity(self):
        self.assertIn("multiplicity-exceeded:AS:3>2", check_shoe(SHOE + ["AS"], 2))

    def test_missing(self):
        f = check_shoe([c for c in SHOE if c != "AS"], 2)
        self.assertIn("missing-copies:AS:0<2", f)

    def test_unknown(self):
        self.assertIn("unknown-card:XX", check_shoe(SHOE + ["XX"], 2))

    def test_jokers(self):
        self.assertEqual(check_shoe(SHOE + ["JOKER"] * 2, 2, jokers_per_deck=1), [])
        self.assertIn(
            "joker-count:1!=2", check_shoe(SHOE + ["JOKER"], 2, jokers_per_deck=1)
        )

    def test_penetration(self):
        self.assertTrue(
            any(
                x.startswith("penetration-exceeded")
                for x in check_shoe(SHOE, 2, cut_from_back=1)
            )
        )

    def test_invalid_decks(self):
        self.assertEqual(check_shoe([], 0), ["invalid-decks:0"])

    def test_invalid_burn_cut(self):
        f = check_shoe(SHOE, 2, burn_cards=-1, cut_from_back=999)
        self.assertIn("invalid-burn:-1", f)
        self.assertIn("invalid-cut:999", f)


if __name__ == "__main__":
    unittest.main()
