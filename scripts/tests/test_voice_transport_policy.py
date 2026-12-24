import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import unittest
from voice_transport_policy import *


class T(unittest.TestCase):
    def test_ladder(self):
        self.assertEqual(bitrate_kbps(0, 40), 48)
        self.assertEqual(bitrate_kbps(25, 40), 6)

    def test_ceiling(self):
        self.assertEqual(bitrate_kbps(0, 40, ceiling_kbps=16), 16)

    def test_bad(self):
        with self.assertRaises(ValueError):
            bitrate_kbps(-1, 0)

    def test_jitter_bounds(self):
        self.assertEqual(jitter_buffer_ms(0, 0), 20)
        self.assertEqual(jitter_buffer_ms(10000, 10000), 200)

    def test_fec(self):
        self.assertTrue(fec_enabled(5, 24))
        self.assertFalse(fec_enabled(5, 6))
        self.assertFalse(fec_enabled(1, 48))

    def test_topology(self):
        self.assertEqual(topology(3, 1000, 32)["mode"], "mesh")
        self.assertEqual(topology(9, 10**6, 32)["mode"], "sfu")
        self.assertEqual(topology(4, 50, 32)["mode"], "sfu")

    def test_plan(self):
        p = plan(0, 40, 5, 2, 1000)
        self.assertEqual(p["mode"], "mesh")
        self.assertFalse(p["fec"])


if __name__ == "__main__":
    unittest.main()
