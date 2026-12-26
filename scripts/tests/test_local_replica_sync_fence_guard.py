import copy, sys, unittest

sys.path.insert(0, "scripts")
from local_replica_sync_fence_guard import check_replica, _good


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_replica(_good()), [])

    def test_stalefence(self):
        r = copy.deepcopy(_good())
        r["last_write_fence"] = 3
        self.assertTrue(check_replica(r))

    def test_nofence(self):
        r = copy.deepcopy(_good())
        r["fence"] = None
        self.assertTrue(check_replica(r))

    def test_lag(self):
        r = copy.deepcopy(_good())
        r["lag_seconds"] = 9999
        self.assertTrue(check_replica(r))

    def test_degraded(self):
        r = copy.deepcopy(_good())
        r["primary_down"] = True
        self.assertTrue(check_replica(r))

    def test_conflicts(self):
        r = copy.deepcopy(_good())
        r["conflicts"] = 1
        self.assertTrue(check_replica(r))

    def test_lww(self):
        r = copy.deepcopy(_good())
        r["claim_conflict_lww"] = True
        self.assertTrue(check_replica(r))

    def test_noreceipt(self):
        r = copy.deepcopy(_good())
        r["last_sync_receipt"] = None
        self.assertTrue(check_replica(r))


if __name__ == "__main__":
    unittest.main()
