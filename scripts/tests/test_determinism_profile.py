import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from determinism_profile import (
    MODULE_CACHE_SALT,
    PROFILE_ID,
    REQUIRED_PINS,
    canonical_nan_bits,
    conformance,
    fixture_digest,
    profile,
    validate_config,
)

CFG = {
    "runtime_profile_id": PROFILE_ID,
    "module_cache_salt": MODULE_CACHE_SALT,
    "pins": dict(REQUIRED_PINS),
    "memory_ceiling_bytes": 1 << 28,
    "levels": ["L1", "L6"],
}


class T(unittest.TestCase):
    def test_valid_config(self):
        self.assertEqual(validate_config(CFG), [])

    def test_pooled_identity_refused(self):
        bad = dict(CFG, runtime_profile_id="pooled-hub-v1")
        self.assertTrue(validate_config(bad))
        bad = dict(CFG, module_cache_salt="pooled")
        self.assertTrue(validate_config(bad))

    def test_pin_drift_refused(self):
        for key in REQUIRED_PINS:
            pins = dict(REQUIRED_PINS)
            pins[key] = not pins[key]
            self.assertTrue(validate_config(dict(CFG, pins=pins)), key)

    def test_unknown_pin_and_level_refused(self):
        pins = dict(REQUIRED_PINS, wasm_bulk_memory=True)
        self.assertTrue(validate_config(dict(CFG, pins=pins)))
        self.assertTrue(validate_config(dict(CFG, levels=["L4"])))
        self.assertTrue(validate_config(dict(CFG, levels=[])))

    def test_memory_ceiling_upfront_bounded(self):
        self.assertTrue(validate_config(dict(CFG, memory_ceiling_bytes=0)))
        self.assertTrue(validate_config(dict(CFG, memory_ceiling_bytes=1 << 40)))
        cfg = dict(CFG)
        del cfg["memory_ceiling_bytes"]
        self.assertTrue(validate_config(cfg))

    def test_conformance_bytes_and_fuel(self):
        a = {"t": {"output": b"ab", "fuel": 10}}
        self.assertEqual(conformance(a, dict(a)), [])
        self.assertTrue(conformance(a, {"t": {"output": b"ac", "fuel": 10}}))
        self.assertTrue(conformance(a, {"t": {"output": b"ab", "fuel": 11}}))
        self.assertTrue(conformance(a, {}))

    def test_nan_canonical_and_digest(self):
        self.assertEqual(
            canonical_nan_bits(float("nan")), canonical_nan_bits(-float("nan"))
        )
        self.assertNotEqual(canonical_nan_bits(1.0), canonical_nan_bits(2.0))
        self.assertEqual(fixture_digest(b"ab", 10), fixture_digest(b"ab", 10))
        self.assertNotEqual(fixture_digest(b"ab", 10), fixture_digest(b"ab", 11))
        self.assertEqual(profile()["runtime_profile_id"], PROFILE_ID)


if __name__ == "__main__":
    unittest.main()
