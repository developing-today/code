import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from conversion_engine_core import *


def eng():
    e = ConversionEngine()
    e.quote(pair_id="p1", src="A", dst="B", amount_in=10, rate=2, quoted_at=0)
    return e


class T(unittest.TestCase):
    def test_linked_legs(self):
        p = eng().pairs["p1"]
        self.assertEqual([l["leg"] for l in p["legs"]], ["debit", "credit"])
        self.assertEqual(p["amount_out"], 20)

    def test_authorise_and_settle(self):
        e = eng()
        e.authorise(
            pair_id="p1", auth_id="a1", amount_in=10, rate=2, now=10, authoriser="op"
        )
        self.assertEqual(e.settle("p1")[1]["amount"], 20)

    def test_rate_mismatch_rejected(self):
        with self.assertRaises(ConversionError):
            eng().authorise(
                pair_id="p1",
                auth_id="a1",
                amount_in=10,
                rate=3,
                now=10,
                authoriser="op",
            )

    def test_stale_rate_rejected(self):
        with self.assertRaises(ConversionError):
            eng().authorise(
                pair_id="p1",
                auth_id="a1",
                amount_in=10,
                rate=2,
                now=10000,
                authoriser="op",
            )

    def test_replay_refused(self):
        e = eng()
        e.authorise(
            pair_id="p1", auth_id="a1", amount_in=10, rate=2, now=10, authoriser="op"
        )
        e.quote(pair_id="p2", src="A", dst="B", amount_in=1, rate=2, quoted_at=0)
        with self.assertRaises(ConversionError):
            e.authorise(
                pair_id="p2", auth_id="a1", amount_in=1, rate=2, now=10, authoriser="op"
            )

    def test_same_asset_refused(self):
        with self.assertRaises(ConversionError):
            ConversionEngine().quote(
                pair_id="p", src="A", dst="A", amount_in=1, rate=1, quoted_at=0
            )

    def test_settle_before_authorise_refused(self):
        with self.assertRaises(ConversionError):
            eng().settle("p1")


if __name__ == "__main__":
    unittest.main()
