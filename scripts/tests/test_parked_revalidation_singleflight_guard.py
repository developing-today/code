import sys, unittest

sys.path.insert(0, "scripts")
from parked_revalidation_singleflight_guard import Revalidation, validate


def base(**kw):
    d = dict(task="task-1")
    d.update(kw)
    return Revalidation(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_double_lease(self):
        self.assertTrue(
            any("single-flight" in x for x in validate([base(live_leases=2)]))
        )

    def test_unbounded_lease(self):
        self.assertTrue(
            any("exceeds" in x for x in validate([base(lease_seconds=99999)]))
        )

    def test_nonpositive_lease(self):
        self.assertTrue(
            any("positive bound" in x for x in validate([base(lease_seconds=0)]))
        )

    def test_release_by_non_holder(self):
        self.assertTrue(
            any(
                "non-lease-holder" in x
                for x in validate([base(released_by_lease_holder=False)])
            )
        )

    def test_stale_snapshot_release(self):
        self.assertTrue(
            any(
                "stale snapshot" in x
                for x in validate([base(condition_rechecked_in_lease=False)])
            )
        )

    def test_release_unsatisfied(self):
        self.assertTrue(
            any("unsatisfied" in x for x in validate([base(condition_satisfied=False)]))
        )

    def test_expired_not_reclaimable(self):
        self.assertTrue(
            any(
                "not reclaimable" in x
                for x in validate([base(expired_lease_reclaimable=False)])
            )
        )


if __name__ == "__main__":
    unittest.main()
