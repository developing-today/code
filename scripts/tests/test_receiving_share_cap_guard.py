import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from receiving_share_cap_guard import check_receipts

GOOD = [
    {
        "share_id": "s1",
        "cap_bytes": 100,
        "total_bytes": 50,
        "disposition": "accepted",
        "chunk_boundary_checked": True,
        "update_boundary_checked": True,
    }
]


def variant(**kw):
    d = dict(GOOD[0])
    d.update(kw)
    return [d]


class TestReceivingShareCapGuard(unittest.TestCase):
    def test_good_passes(self):
        self.assertEqual(check_receipts(GOOD), [])

    def test_over_cap_accepted(self):
        self.assertTrue(
            any("over cap" in f for f in check_receipts(variant(total_bytes=500)))
        )

    def test_over_cap_paused_with_position(self):
        self.assertEqual(
            check_receipts(
                variant(total_bytes=500, disposition="paused", paused_position=100)
            ),
            [],
        )

    def test_paused_without_position(self):
        self.assertTrue(
            any(
                "without recorded" in f
                for f in check_receipts(variant(total_bytes=500, disposition="paused"))
            )
        )

    def test_cap_missing(self):
        self.assertTrue(
            any("cap missing" in f for f in check_receipts(variant(cap_bytes=None)))
        )

    def test_size_unknown(self):
        self.assertTrue(
            any("size unknown" in f for f in check_receipts(variant(total_bytes=None)))
        )

    def test_boundary_unchecked(self):
        fs = check_receipts(
            variant(chunk_boundary_checked=False, update_boundary_checked=False)
        )
        self.assertEqual(len([f for f in fs if "boundary" in f]), 2)

    def test_duplicate_and_unknown(self):
        fs = check_receipts(GOOD + [dict(GOOD[0], disposition="merged")])
        self.assertTrue(any("duplicate" in f for f in fs))
        self.assertTrue(any("unknown disposition" in f for f in fs))


if __name__ == "__main__":
    unittest.main()
