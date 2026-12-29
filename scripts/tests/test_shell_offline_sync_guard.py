import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import shell_offline_sync_guard as guard


GOOD = {
    "shell": "mobile",
    "hosted_required": False,
    "self_host_usable": True,
    "queued_ops": 3,
    "offline_queue_durable": True,
    "offline_writes": True,
    "sync_conflict_policy": "surface",
    "capabilities_missing": ["hw-keys"],
    "degradation_declared": True,
    "direct_peer_transfer": True,
    "sync_state": "pending",
}


class GuardTest(unittest.TestCase):
    def test_good_clean(self):
        r = copy.deepcopy(GOOD)
        self.assertEqual(guard.validate(r), [])

    def test_hosted_required(self):
        r = copy.deepcopy(GOOD)
        r["hosted_required"] = True
        self.assertTrue(guard.validate(r))

    def test_not_self_host(self):
        r = copy.deepcopy(GOOD)
        r["self_host_usable"] = False
        self.assertTrue(guard.validate(r))

    def test_queue_not_durable(self):
        r = copy.deepcopy(GOOD)
        r["offline_queue_durable"] = False
        self.assertTrue(guard.validate(r))

    def test_silent_conflict(self):
        r = copy.deepcopy(GOOD)
        r["sync_conflict_policy"] = "last-writer-wins"
        self.assertTrue(guard.validate(r))

    def test_degradation_hidden(self):
        r = copy.deepcopy(GOOD)
        r["degradation_declared"] = False
        self.assertTrue(guard.validate(r))

    def test_no_peer_transfer(self):
        r = copy.deepcopy(GOOD)
        r["direct_peer_transfer"] = False
        self.assertTrue(guard.validate(r))

    def test_synced_while_queued(self):
        r = copy.deepcopy(GOOD)
        r["sync_state"] = "synced"
        self.assertTrue(guard.validate(r))


if __name__ == "__main__":
    unittest.main()
