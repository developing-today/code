import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from blob_dedup_scope import (
    DedupScope,
    DeletionGate,
    deletion_eligible,
    locators_leak_across,
)

KEY = b"k" * 32


class BlobDedupScopeTests(unittest.TestCase):
    def test_tenant_locators_differ_across_tenants_and_jurisdictions(self):
        a = DedupScope("tenant", "acme", "us", KEY)
        b = DedupScope("tenant", "globex", "us", KEY)
        c = DedupScope("tenant", "acme", "eu", KEY)
        self.assertFalse(locators_leak_across(a, b, b"content"))
        self.assertFalse(locators_leak_across(a, c, b"content"))
        self.assertTrue(
            locators_leak_across(a, DedupScope("tenant", "acme", "us", KEY), b"content")
        )

    def test_tenant_locator_never_equals_plain_digest(self):
        tenant = DedupScope("tenant", "acme", "us", KEY)
        local = DedupScope("local")
        public = DedupScope("public")
        self.assertFalse(locators_leak_across(tenant, local, b"content"))
        self.assertTrue(locators_leak_across(local, public, b"content"))

    def test_tenant_scope_validation(self):
        with self.assertRaises(ValueError):
            DedupScope("tenant", "", "us", KEY)
        with self.assertRaises(ValueError):
            DedupScope("tenant", "acme", "us", b"short")
        with self.assertRaises(ValueError):
            DedupScope("shared")

    def test_convergent_key_refused_in_tenant_scope_only(self):
        self.assertFalse(
            DedupScope("tenant", "acme", "us", KEY).convergent_key_allowed()
        )
        self.assertTrue(DedupScope("local").convergent_key_allowed())
        self.assertTrue(DedupScope("public").convergent_key_allowed())

    def test_deletion_eligible_only_when_all_clear(self):
        self.assertEqual(
            deletion_eligible(DeletionGate(0, 0, 0, 3, 3)), (True, "eligible")
        )

    def test_deletion_blocked_by_each_guard(self):
        self.assertEqual(
            deletion_eligible(DeletionGate(1, 0, 0, 3, 3))[1], "referenced"
        )
        self.assertEqual(
            deletion_eligible(DeletionGate(0, 1, 0, 3, 3))[1], "waiting-pool-lease"
        )
        self.assertEqual(
            deletion_eligible(DeletionGate(0, 0, 1, 3, 3))[1], "upload-intent-lease"
        )
        self.assertEqual(
            deletion_eligible(DeletionGate(0, 0, 0, 2, 3))[1], "stale-generation"
        )

    def test_negative_counts_refused(self):
        with self.assertRaises(ValueError):
            deletion_eligible(DeletionGate(-1, 0, 0, 3, 3))


if __name__ == "__main__":
    unittest.main()
