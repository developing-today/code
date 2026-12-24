import sys, unittest

sys.path.insert(0, "scripts")
from flatfile_capture_bridge_guard import *

GOOD = {
    "ring_capacity_bytes": 1024,
    "mac_authenticated": True,
    "seal_interval_ms": 250,
    "compression": "zstd",
    "entries_per_segment": 1,
    "signed_entries": True,
    "drop_policy": "block",
}


class T(unittest.TestCase):
    def test_rate_warrants(self):
        self.assertTrue(bridge_warranted(10000, 16))

    def test_tick_warrants(self):
        self.assertTrue(bridge_warranted(1, 0.5))

    def test_not_warranted(self):
        self.assertFalse(bridge_warranted(1, 16))

    def test_good_config(self):
        self.assertEqual(validate_config(GOOD), [])

    def test_mac_required(self):
        self.assertTrue(validate_config(dict(GOOD, mac_authenticated=False)))

    def test_silent_drop_refused(self):
        self.assertTrue(validate_config(dict(GOOD, drop_policy="drop")))

    def test_seal_due(self):
        seg = {
            "seq": 1,
            "opened_ms": 0,
            "seal_interval_ms": 250,
            "first_event": 1,
            "last_event": 9,
            "mac_ok": True,
        }
        self.assertEqual(seal_decision(seg, 300)[0], "seal")
        self.assertEqual(seal_decision(seg, 10)[0], "open")

    def test_gap_named(self):
        self.assertTrue(
            audit_sequence([{"seq": 1, "blob_ref": "a"}, {"seq": 3, "blob_ref": "b"}])
        )


if __name__ == "__main__":
    unittest.main()
