import os
import sys
import unittest

sys.path.insert(
    0, os.path.join(os.path.dirname(__file__), "..")
)

import otel_pprof_extension_guard as guard


def config(block, enabled=("pprof",)):
    return {
        "extensions": {"pprof": block},
        "service": {"extensions": list(enabled)},
    }


class PprofGuardTest(unittest.TestCase):
    def test_loopback_default_passes(self):
        self.assertEqual(guard.validate_pprof_extension(config({})), [])
        self.assertEqual(
            guard.validate_pprof_extension(
                config({"endpoint": "127.0.0.1:1777"})
            ),
            [],
        )
        self.assertEqual(
            guard.validate_pprof_extension(config({"endpoint": "[::1]:1777"})),
            [],
        )

    def test_wildcard_and_routable_binds_flagged(self):
        for endpoint in ("0.0.0.0:1777", "192.168.1.10:1777", ":1777"):
            self.assertTrue(
                guard.validate_pprof_extension(config({"endpoint": endpoint})),
                endpoint,
            )

    def test_defined_but_not_enabled_flagged(self):
        findings = guard.validate_pprof_extension(
            config({"endpoint": "localhost:1777"}, enabled=())
        )
        self.assertTrue(any("service.extensions" in f for f in findings))

    def test_nonzero_fractions_flagged_in_production(self):
        block = {"endpoint": "localhost:1777", "block_profile_fraction": 0.1}
        self.assertTrue(guard.validate_pprof_extension(config(block)))
        self.assertEqual(
            guard.validate_pprof_extension(
                config(block), diagnostic_window=True
            ),
            [],
        )

    def test_zero_fractions_pass(self):
        block = {
            "endpoint": "localhost:1777",
            "block_profile_fraction": 0,
            "mutex_profile_fraction": 0,
        }
        self.assertEqual(guard.validate_pprof_extension(config(block)), [])

    def test_fraction_range_and_type_checked(self):
        for value in (-0.1, 1.5, "often", True):
            block = {"mutex_profile_fraction": value}
            self.assertTrue(
                guard.validate_pprof_extension(config(block)), repr(value)
            )

    def test_no_pprof_extension_is_fine(self):
        self.assertEqual(guard.validate_pprof_extension({}), [])
        self.assertEqual(
            guard.validate_pprof_extension(
                {"extensions": {"health_check": {}}, "service": {}}
            ),
            [],
        )

    def test_named_instance_checked(self):
        cfg = {
            "extensions": {"pprof/debug": {"endpoint": "0.0.0.0:1777"}},
            "service": {"extensions": ["pprof/debug"]},
        }
        self.assertTrue(guard.validate_pprof_extension(cfg))


if __name__ == "__main__":
    unittest.main()
