import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from origin_socket_health_guard import validate_origin_health

R = {
    "socket_unit_active": True,
    "service_local_health_ok": True,
    "tunnel_connectors_ready": True,
    "reported_healthy": True,
    "watchdog_checks_socket_unit": True,
    "socket_auto_restart_or_alert": True,
    "declared_ports": [4801, 4879],
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate_origin_health(R), [])

    def test_dead_socket_not_healthy(self):
        self.assertTrue(
            validate_origin_health(
                dict(R, socket_unit_active=False, socket_failure_named=True)
            )
        )

    def test_dead_socket_unnamed_refused(self):
        self.assertTrue(
            validate_origin_health(
                dict(R, socket_unit_active=False, reported_healthy=False)
            )
        )

    def test_watchdog_must_check_socket(self):
        self.assertTrue(
            validate_origin_health(dict(R, watchdog_checks_socket_unit=False))
        )

    def test_no_restart_or_alert_refused(self):
        self.assertTrue(
            validate_origin_health(dict(R, socket_auto_restart_or_alert=False))
        )

    def test_port_split_exact(self):
        self.assertTrue(validate_origin_health(dict(R, declared_ports=[4801])))

    def test_502_needs_origin_check(self):
        self.assertTrue(
            validate_origin_health(dict(R, public_502_without_origin_check=True))
        )

    def test_cause_recorded(self):
        self.assertTrue(validate_origin_health(dict(R, failure_cause_unrecorded=True)))


if __name__ == "__main__":
    unittest.main()
