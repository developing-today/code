import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import rfc9520_failure_cache as fc  # noqa: E402


def config(**overrides):
    base = dict(
        name="resolver-a",
        failure_ttl_seconds=60,
        backoff_kind="exponential",
        backoff_initial_seconds=1,
        backoff_max_seconds=300,
        failure_cache_bytes=16 * 1024 * 1024,
        main_cache_bytes=512 * 1024 * 1024,
        failure_cache_isolated=True,
    )
    base.update(overrides)
    return fc.ResolverFailureCache(**base)


def codes(findings):
    return {f.code for f in findings}


class FailureCacheAuditTest(unittest.TestCase):
    def test_compliant_resolver_passes(self):
        self.assertEqual(fc.validate(config()), [])
        self.assertEqual(
            fc.validate(config(backoff_kind="linear",
                               failure_ttl_seconds=1)), [])
        self.assertEqual(fc.validate(config(failure_ttl_seconds=300)), [])

    def test_ttl_bounds_enforced(self):
        for ttl in (0, 0.5, 301, 3600):
            self.assertIn("failure-ttl-out-of-bounds",
                          codes(fc.validate(config(failure_ttl_seconds=ttl))),
                          ttl)

    def test_backoff_kind_and_window(self):
        self.assertIn("backoff-kind",
                      codes(fc.validate(config(backoff_kind="fixed"))))
        self.assertIn("backoff-kind",
                      codes(fc.validate(config(backoff_kind="none"))))
        self.assertIn(
            "backoff-initial-too-small",
            codes(fc.validate(config(backoff_initial_seconds=0))))
        self.assertIn(
            "backoff-max-below-initial",
            codes(fc.validate(config(backoff_initial_seconds=60,
                                     backoff_max_seconds=30))))
        self.assertIn(
            "backoff-max-too-large",
            codes(fc.validate(config(backoff_max_seconds=600))))

    def test_failure_cache_cap_isolation(self):
        self.assertIn("failure-cache-uncapped",
                      codes(fc.validate(config(failure_cache_bytes=0))))
        self.assertIn(
            "failure-cache-not-isolated",
            codes(fc.validate(config(failure_cache_isolated=False))))
        self.assertIn(
            "failure-cache-cap-not-smaller",
            codes(fc.validate(config(
                failure_cache_bytes=512 * 1024 * 1024))))

    def test_audit_records_values_per_resolver(self):
        records = fc.audit([config(), config(name="resolver-b",
                                             failure_ttl_seconds=999)])
        self.assertEqual([r.name for r in records],
                         ["resolver-a", "resolver-b"])
        self.assertTrue(records[0].ok)
        self.assertFalse(records[1].ok)
        self.assertEqual(records[1].failure_ttl_seconds, 999)
        self.assertEqual(records[0].backoff_kind, "exponential")
        self.assertTrue(records[0].failure_cache_isolated)


if __name__ == "__main__":
    unittest.main()
