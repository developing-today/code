import sys, unittest

sys.path.insert(0, "scripts")
from origin_socket_watchdog import Probes, diagnose, port_split


class T(unittest.TestCase):
    def test_dead_socket_named(self):
        self.assertEqual(diagnose(Probes(True, True, False, False))[0], "origin-socket")

    def test_healthy(self):
        self.assertEqual(diagnose(Probes(True, True, True, True))[0], "none")

    def test_edge_first(self):
        self.assertEqual(diagnose(Probes(False, True, False, False))[0], "tunnel-edge")

    def test_service_before_socket(self):
        self.assertEqual(diagnose(Probes(True, False, False, False))[0], "service")

    def test_unknown_pages(self):
        self.assertEqual(diagnose(Probes(True, True, True, False))[0], "unknown")

    def test_fallback_flagged(self):
        self.assertEqual(diagnose(Probes(True, True, False, True))[0], "origin-socket")

    def test_port_split(self):
        self.assertTrue(any("4801" in f for f in port_split({4801}, {4879}, False)))

    def test_bridge_is_finding(self):
        self.assertTrue(port_split({4879}, {4879}, True))


if __name__ == "__main__":
    unittest.main()
