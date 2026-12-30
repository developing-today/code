import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from read_txn_lifetime_guard import check_handlers

GOOD = [
    {
        "name": "ui",
        "store": "sqlite-wal",
        "max_read_txn_s": 5,
        "oldest_snapshot_age_s": 1,
        "checkpoint_or_reclaim_bounded": True,
    }
]


def variant(**kw):
    d = dict(GOOD[0])
    d.update(kw)
    return [d]


class TestReadTxnLifetimeGuard(unittest.TestCase):
    def test_good_passes(self):
        self.assertEqual(check_handlers(GOOD), [])

    def test_age_over_bound(self):
        self.assertTrue(
            any(
                "exceeds bound" in f
                for f in check_handlers(variant(oldest_snapshot_age_s=6))
            )
        )

    def test_bound_missing(self):
        self.assertTrue(
            any(
                "bound missing" in f
                for f in check_handlers(variant(max_read_txn_s=None))
            )
        )

    def test_age_unknown(self):
        self.assertTrue(
            any(
                "age unknown" in f
                for f in check_handlers(variant(oldest_snapshot_age_s=None))
            )
        )

    def test_store_unknown(self):
        self.assertTrue(
            any("unclassified" in f for f in check_handlers(variant(store="leveldb")))
        )

    def test_reclaim_unbounded(self):
        self.assertTrue(
            any(
                "not proven bounded" in f
                for f in check_handlers(variant(checkpoint_or_reclaim_bounded=False))
            )
        )

    def test_snapshot_across_await(self):
        self.assertTrue(
            any(
                "across an await" in f
                for f in check_handlers(variant(holds_snapshot_across_await=True))
            )
        )

    def test_duplicate_handler(self):
        self.assertTrue(any("duplicate handler" in f for f in check_handlers(GOOD * 2)))


if __name__ == "__main__":
    unittest.main()
