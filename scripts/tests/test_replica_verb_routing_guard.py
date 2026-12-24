import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from replica_verb_routing_guard import (
    LocalLeases, RoutingError, check_snapshot_refresh, mode_report,
    route_verb)


class ReplicaVerbRoutingGuardTest(unittest.TestCase):
    def test_broker_ok_routes_broker(self):
        self.assertEqual(route_verb("claim", broker_ok=True),
                         ("broker", "normal"))

    def test_broker_down_fresh_snapshot_routes_replica(self):
        route, mode = route_verb("heartbeat", broker_ok=False,
                                 snapshot_age_s=60)
        self.assertEqual(route, "local_replica")
        self.assertEqual(mode, "db-degraded/local-replica")

    def test_no_snapshot_fails_closed(self):
        with self.assertRaises(RoutingError):
            route_verb("claim", broker_ok=False)

    def test_stale_snapshot_fails_closed(self):
        with self.assertRaises(RoutingError):
            route_verb("claim", broker_ok=False, snapshot_age_s=9999)

    def test_unknown_verb_refused(self):
        with self.assertRaises(RoutingError):
            route_verb("delete", broker_ok=True)

    def test_heartbeat_requires_local_lease(self):
        leases = LocalLeases()
        with self.assertRaises(RoutingError):
            leases.heartbeat("t1", "felix")
        leases.claim("t1", "felix")
        self.assertTrue(leases.heartbeat("t1", "felix"))
        with self.assertRaises(RoutingError):
            leases.heartbeat("t1", "other")

    def test_checkpoint_requires_lease_and_note(self):
        leases = LocalLeases()
        leases.claim("t1", "felix")
        with self.assertRaises(RoutingError):
            leases.checkpoint("t1", "felix", "")
        self.assertTrue(leases.checkpoint("t1", "felix", "progress"))

    def test_refresh_and_mode_report(self):
        with self.assertRaises(RoutingError):
            check_snapshot_refresh(broker_served=False, rich_rows=True)
        self.assertTrue(check_snapshot_refresh(
            broker_served=True, rich_rows=True))
        self.assertFalse(mode_report(
            routing_landed=False, route="local_replica")["replica_leg"])
        self.assertTrue(mode_report(
            routing_landed=True, route="local_replica")["replica_leg"])


if __name__ == "__main__":
    unittest.main()
