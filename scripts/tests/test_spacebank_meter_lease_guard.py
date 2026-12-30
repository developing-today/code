import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from spacebank_meter_lease_guard import (
    validate_caps,
    jittered_renewal_offset,
    renewal_instant,
    storm_check,
)

CAPS = {"storage_bytes": 1024, "compute_units": 10, "bandwidth_bytes_per_sec": 4096}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_caps(CAPS), [])

    def test_missing_cap(self):
        self.assertTrue(
            any("missing cap" in f for f in validate_caps({"storage_bytes": 1}))
        )

    def test_nonpositive(self):
        self.assertTrue(validate_caps(dict(CAPS, compute_units=0)))

    def test_bool_refused(self):
        self.assertTrue(validate_caps(dict(CAPS, compute_units=True)))

    def test_attenuation_shrink_ok(self):
        self.assertEqual(validate_caps(dict(CAPS, storage_bytes=512), CAPS), [])

    def test_attenuation_widen_refused(self):
        self.assertTrue(
            any(
                "widened" in f
                for f in validate_caps(dict(CAPS, storage_bytes=2048), CAPS)
            )
        )

    def test_jitter_deterministic_bounded(self):
        a = jittered_renewal_offset("lease-1", 3600)
        self.assertEqual(a, jittered_renewal_offset("lease-1", 3600))
        self.assertTrue(0 <= a <= 900)
        self.assertLessEqual(renewal_instant("lease-1", 100, 3600), 3700)

    def test_no_storm_and_bad_ttl(self):
        self.assertEqual(storm_check([f"lease-{i}" for i in range(200)], 3600), [])
        with self.assertRaises(ValueError):
            jittered_renewal_offset("x", 0)


if __name__ == "__main__":
    unittest.main()
