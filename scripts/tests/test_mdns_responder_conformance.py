import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from mdns_responder_conformance import (
    accept_packet,
    probe_schedule,
    ConflictBrake,
    is_link_local,
)


class T(unittest.TestCase):
    def test_link_local_v4(self):
        self.assertTrue(is_link_local("169.254.9.9"))

    def test_link_local_v6(self):
        self.assertTrue(is_link_local("fe80::1"))

    def test_routable_rejected(self):
        self.assertFalse(accept_packet("192.168.1.5", 255)[0])
        self.assertFalse(accept_packet("8.8.8.8", 255)[0])

    def test_ttl_must_be_255(self):
        self.assertFalse(accept_packet("169.254.1.1", 64)[0])
        self.assertTrue(accept_packet("169.254.1.1", 255)[0])

    def test_probe_schedule(self):
        self.assertEqual(probe_schedule(), [0, 250, 500])

    def test_probe_schedule_offset(self):
        self.assertEqual(probe_schedule(1000), [1000, 1250, 1500])

    def test_conflict_brake_trips_after_15(self):
        b = ConflictBrake()
        for i in range(15):
            self.assertTrue(b.record_conflict(i * 0.1))
        self.assertFalse(b.record_conflict(1.6))
        self.assertTrue(b.braked(1.6))

    def test_conflict_window_expires(self):
        b = ConflictBrake()
        for i in range(16):
            b.record_conflict(i * 0.1)
        self.assertFalse(b.braked(20.0))


if __name__ == "__main__":
    unittest.main()
