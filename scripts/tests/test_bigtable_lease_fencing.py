import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bigtable_lease_fencing import LeaseManager, MetadataRouter


class T(unittest.TestCase):
    def test_acquire_and_contention(self):
        m = LeaseManager()
        lease = m.acquire("t1", "a", now=0.0, ttl=30.0)
        self.assertEqual(lease.epoch, 1)
        self.assertIsNone(m.acquire("t1", "b", now=10.0, ttl=30.0))

    def test_takeover_after_expiry_bumps_epoch(self):
        m = LeaseManager()
        m.acquire("t1", "a", now=0.0, ttl=30.0)
        lease = m.acquire("t1", "b", now=31.0, ttl=30.0)
        self.assertEqual((lease.holder, lease.epoch), ("b", 2))

    def test_stale_holder_write_fenced(self):
        m = LeaseManager()
        old = m.acquire("t1", "a", now=0.0, ttl=30.0)
        m.acquire("t1", "b", now=31.0, ttl=30.0)
        self.assertFalse(m.check_write("t1", "a", old.epoch, now=32.0))
        self.assertTrue(m.must_stop(old, now=32.0))

    def test_renew_extends_but_not_after_lapse(self):
        m = LeaseManager()
        lease = m.acquire("t1", "a", now=0.0, ttl=30.0)
        self.assertTrue(m.renew(lease, now=20.0, ttl=30.0))
        self.assertTrue(m.check_write("t1", "a", lease.epoch, now=45.0))
        self.assertFalse(m.renew(lease, now=60.0, ttl=30.0))

    def test_expired_holder_must_stop(self):
        m = LeaseManager()
        lease = m.acquire("t1", "a", now=0.0, ttl=30.0)
        self.assertFalse(m.must_stop(lease, now=29.0))
        self.assertTrue(m.must_stop(lease, now=30.0))

    def test_metadata_cache_avoids_master(self):
        router = MetadataRouter({"t1": ("a", 1)}, ttl=60.0)
        self.assertEqual(router.lookup("t1", now=0.0), ("a", 1))
        self.assertEqual(router.lookup("t1", now=30.0), ("a", 1))
        self.assertEqual(router.master_lookups, 1)
        router.lookup("t1", now=61.0)
        self.assertEqual(router.master_lookups, 2)
        self.assertIsNone(router.lookup("missing", now=61.0))

    def test_stale_epoch_invalidates_route(self):
        router = MetadataRouter({"t1": ("a", 1)}, ttl=60.0)
        router.lookup("t1", now=0.0)
        self.assertFalse(router.invalidate_if_stale("t1", seen_epoch=1))
        self.assertTrue(router.invalidate_if_stale("t1", seen_epoch=2))
        router.lookup("t1", now=1.0)
        self.assertEqual(router.master_lookups, 2)


if __name__ == "__main__":
    unittest.main()
