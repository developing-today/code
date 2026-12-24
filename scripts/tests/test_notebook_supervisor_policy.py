import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from notebook_supervisor_policy import (
    MAX_BACKOFF_SECONDS,
    Supervisor,
    SupervisorError,
    backoff,
    choose_route,
)


class T(unittest.TestCase):
    def test_reachability_grants_nothing(self):
        r = choose_route(primary_up=False, allowed_replicas=[], reachable=["peer1"])
        self.assertEqual(r["route"], "local_only")
        r = choose_route(
            primary_up=False, allowed_replicas=["peer1"], reachable=["peer1"]
        )
        self.assertEqual((r["route"], r["confirmed"]), ("peer1", "peer"))
        self.assertEqual(
            choose_route(primary_up=True, allowed_replicas=[], reachable=[])[
                "confirmed"
            ],
            "server",
        )

    def test_one_sync_per_document(self):
        s = Supervisor("doc")
        s.begin_sync()
        with self.assertRaises(SupervisorError):
            s.begin_sync()
        s.end_sync()
        s.begin_sync()

    def test_backoff_bounded_deterministic(self):
        self.assertEqual(backoff(3), backoff(3))
        self.assertLessEqual(backoff(30), MAX_BACKOFF_SECONDS)
        self.assertGreaterEqual(backoff(5), backoff(0))

    def test_flap_damping_and_ack_boundary(self):
        s = Supervisor("doc")
        with self.assertRaises(SupervisorError):
            s.switch_route("peer1", 0, acknowledged=False)
        for i, route in enumerate(["peer1", "primary", "peer1"]):
            self.assertTrue(
                s.switch_route(route, i * 10, acknowledged=True)["switched"]
            )
        r = s.switch_route("primary", 40, acknowledged=True)
        self.assertFalse(r["switched"])
        self.assertEqual(r["reason"], "flap_damped")

    def test_persist_before_send_reconcile_before_retry(self):
        s = Supervisor("doc")
        s.persist_edit("e1")
        s.persist_edit("e1")
        self.assertEqual(s.status()["local_pending"], 1)
        self.assertEqual(
            s.resolve_unknown("e1", reconciled=False)["action"], "reconcile_first"
        )
        self.assertEqual(s.resolve_unknown("e1", reconciled=True)["action"], "resolved")

    def test_grant_change_stops_sharing(self):
        s = Supervisor("doc")
        s.grant_changed()
        self.assertFalse(s.status()["sharing"])
        with self.assertRaises(SupervisorError):
            s.begin_sync()

    def test_late_old_route_completion_cursor(self):
        s = Supervisor("doc")
        s.switch_route("peer1", 0, acknowledged=True)
        late = s.complete("primary", 99)
        self.assertFalse(late["advanced"])
        self.assertTrue(s.complete("peer1", 5)["advanced"])
        self.assertEqual(s.complete("peer1", 3)["cursor"], 5)


if __name__ == "__main__":
    unittest.main()
