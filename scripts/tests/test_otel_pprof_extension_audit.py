import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from otel_pprof_extension_audit import (PprofAuditError, audit_config,
                                        audit_text, split_endpoint)


def cfg(block, enabled=("pprof",)):
    return {"extensions": {"pprof": block},
            "service": {"extensions": list(enabled)}}


class PprofAuditTests(unittest.TestCase):
    def test_loopback_zero_fractions_clean(self):
        self.assertEqual(audit_config(cfg(
            {"endpoint": "localhost:1777",
             "block_profile_fraction": 0,
             "mutex_profile_fraction": 0})), [])

    def test_all_interfaces_flagged(self):
        for ep in ("0.0.0.0:1777", "[::]:1777"):
            self.assertIn("pprof-bound-all-interfaces",
                          audit_config(cfg({"endpoint": ep})))

    def test_non_loopback_flagged_ipv6_loopback_ok(self):
        self.assertIn("pprof-not-loopback",
                      audit_config(cfg({"endpoint": "10.0.0.5:1777"})))
        self.assertEqual(
            audit_config(cfg({"endpoint": "[::1]:1777"})), [])

    def test_nonzero_fractions_production_only(self):
        block = {"endpoint": "127.0.0.1:1777",
                 "block_profile_fraction": 0.1,
                 "mutex_profile_fraction": 1}
        got = audit_config(cfg(block))
        self.assertIn(
            "pprof-block_profile_fraction-nonzero-in-production", got)
        self.assertIn(
            "pprof-mutex_profile_fraction-nonzero-in-production", got)
        self.assertEqual(audit_config(cfg(block),
                                      environment="staging"), [])

    def test_fraction_range_and_type(self):
        got = audit_config(cfg({"block_profile_fraction": 2,
                                "mutex_profile_fraction": "high"}))
        self.assertIn("pprof-block_profile_fraction-out-of-range", got)
        self.assertIn("pprof-mutex_profile_fraction-not-a-number", got)

    def test_defined_not_enabled_and_vice_versa(self):
        self.assertIn("pprof-defined-not-enabled",
                      audit_config(cfg({}, enabled=())))
        self.assertIn("pprof-enabled-not-defined", audit_config(
            {"extensions": {}, "service": {"extensions": ["pprof"]}}))
        self.assertEqual(audit_config({"extensions": {},
                                       "service": {}}), [])

    def test_split_endpoint(self):
        self.assertEqual(split_endpoint("localhost:1777"),
                         ("localhost", 1777))
        self.assertEqual(split_endpoint("[::1]:1777"), ("::1", 1777))
        self.assertEqual(split_endpoint("localhost"),
                         ("localhost", 1777))
        with self.assertRaises(PprofAuditError):
            split_endpoint("[::1:1777")
        with self.assertRaises(PprofAuditError):
            split_endpoint("localhost:http")

    def test_audit_text(self):
        text = ("extensions:\n  pprof:\n"
                "    endpoint: 0.0.0.0:1777\n"
                "    block_profile_fraction: 0.5\n"
                "service:\n  extensions: [pprof]\n")
        got = audit_text(text)
        self.assertIn("pprof-bound-all-interfaces", got)
        self.assertIn(
            "pprof-block_profile_fraction-nonzero-in-production", got)
        clean = ("extensions:\n  pprof:\n"
                 "    endpoint: localhost:1777\n"
                 "service:\n  extensions: [pprof]\n")
        self.assertEqual(audit_text(clean), [])


if __name__ == "__main__":
    unittest.main()
