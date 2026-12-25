import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from metadata_stamp_durability_guard import evaluate


def stamp(**kw):
    base = {
        "key": "a",
        "epoch": 1,
        "durable": True,
        "value_digest": "d",
        "readback_digest": "d",
        "readback_epoch": 5,
    }
    base.update(kw)
    return base


def codes(rows, restart=5):
    return {f["code"] for f in evaluate(rows, restart)}


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(evaluate([stamp()], 5), [])

    def test_not_durable(self):
        self.assertEqual(codes([stamp(durable=False)]), {"stamp-not-durable"})

    def test_lost_no_readback(self):
        self.assertEqual(
            codes([stamp(readback_epoch=None, readback_digest=None)]),
            {"stamp-lost-on-restart"},
        )

    def test_lost_stale_readback(self):
        self.assertEqual(codes([stamp(readback_epoch=4)]), {"stamp-lost-on-restart"})

    def test_fresh_stamp_after_restart_ok(self):
        self.assertEqual(
            evaluate([stamp(epoch=6, readback_epoch=None, readback_digest=None)], 5), []
        )

    def test_digest_mismatch(self):
        self.assertEqual(codes([stamp(readback_digest="x")]), {"digest-mismatch"})

    def test_missing_digest(self):
        self.assertEqual(
            codes([stamp(value_digest=None, readback_digest=None)]), {"missing-digest"}
        )

    def test_epoch_regression(self):
        self.assertEqual(codes([stamp(epoch=3), stamp(epoch=2)]), {"epoch-regression"})

    def test_without_key(self):
        self.assertEqual(codes([stamp(key=None)]), {"stamp-without-key"})


if __name__ == "__main__":
    unittest.main()
