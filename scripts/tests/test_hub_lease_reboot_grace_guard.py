import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from hub_lease_reboot_grace_guard import check_hub

GOOD = {
    "lease_interval_s": 30,
    "grace_s": 30,
    "reboot_at": 1000,
    "grants": [
        {"id": "a", "kind": "reclaim", "at": 1010, "prior_lease": True},
        {"id": "b", "kind": "new_conflicting", "at": 1040},
    ],
}


def variant(**kw):
    import copy

    d = copy.deepcopy(GOOD)
    d.update(kw)
    return d


class TestHubLeaseRebootGraceGuard(unittest.TestCase):
    def test_good_passes(self):
        self.assertEqual(check_hub(GOOD), [])

    def test_conflicting_in_grace(self):
        d = variant(grants=[{"id": "c", "kind": "new_conflicting", "at": 1005}])
        self.assertTrue(any("during reboot grace" in f for f in check_hub(d)))

    def test_grace_over_interval(self):
        self.assertTrue(
            any(
                "exceeds one lease interval" in f
                for f in check_hub(variant(grace_s=31))
            )
        )

    def test_grace_missing(self):
        self.assertTrue(
            any("grace period missing" in f for f in check_hub(variant(grace_s=None)))
        )

    def test_reclaim_without_prior(self):
        d = variant(grants=[{"id": "c", "kind": "reclaim", "at": 1005}])
        self.assertTrue(any("without a prior lease" in f for f in check_hub(d)))

    def test_reclaim_after_grace(self):
        d = variant(
            grants=[{"id": "c", "kind": "reclaim", "at": 1030, "prior_lease": True}]
        )
        self.assertTrue(any("after grace expiry" in f for f in check_hub(d)))

    def test_duplicate_ids(self):
        d = variant(
            grants=[{"id": "c", "kind": "reclaim", "at": 1005, "prior_lease": True}] * 2
        )
        self.assertTrue(any("duplicate grant" in f for f in check_hub(d)))

    def test_unknown_kind_and_timing(self):
        d = variant(
            grants=[
                {"id": "c", "kind": "steal", "at": 1005},
                {"id": "d", "kind": "reclaim"},
            ]
        )
        fs = check_hub(d)
        self.assertTrue(any("unknown kind" in f for f in fs))
        self.assertTrue(any("timing unknown" in f for f in fs))


if __name__ == "__main__":
    unittest.main()
