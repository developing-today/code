import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from card_deck_variant_guard import check_burn_sort, check_deck

RANKS = ["7", "8", "9", "10", "J", "Q", "K", "A"]
SUITS = ["S", "H", "D", "C"]
DECK32 = [(r, s) for s in SUITS for r in RANKS]


class T(unittest.TestCase):
    def test_short32_clean(self):
        self.assertEqual(check_deck("short32", DECK32, RANKS, SUITS), [])

    def test_wrong_size(self):
        self.assertTrue(
            any(
                x.startswith("wrong-size")
                for x in check_deck("short32", DECK32[:-1], RANKS, SUITS)
            )
        )

    def test_duplicate_named(self):
        d = DECK32[:-1] + [DECK32[0]]
        self.assertIn("duplicate-cards:short32", check_deck("short32", d, RANKS, SUITS))

    def test_pinochle_pairs_clean(self):
        ranks = ["9", "10", "J", "Q", "K", "A"]
        d = [(r, s) for s in SUITS for r in ranks] * 2
        self.assertEqual(check_deck("pinochle48", d, ranks, SUITS), [])

    def test_pinochle_triple_named(self):
        ranks = ["9", "10", "J", "Q", "K", "A"]
        d = [(r, s) for s in SUITS for r in ranks] * 2
        d[0] = d[1]
        self.assertTrue(
            any(
                x.startswith("pinochle-count")
                for x in check_deck("pinochle48", d, ranks, SUITS)
            )
        )

    def test_rank_outside(self):
        d = DECK32[:-1] + [("2", "S")]
        self.assertIn("rank-outside-variant:2", check_deck("short32", d, RANKS, SUITS))

    def test_unknown_variant(self):
        self.assertEqual(
            check_deck("tarot78", [], RANKS, SUITS), ["unknown-variant:tarot78"]
        )

    def test_burn_sort(self):
        self.assertEqual(
            check_burn_sort(DECK32, DECK32[:3], DECK32[3:], sorted(DECK32)), []
        )
        self.assertIn(
            "burn-not-from-top",
            check_burn_sort(DECK32, DECK32[1:4], DECK32[4:], sorted(DECK32)),
        )
        self.assertIn(
            "sort-not-a-permutation", check_burn_sort(DECK32, [], DECK32, DECK32[:-1])
        )


if __name__ == "__main__":
    unittest.main()
