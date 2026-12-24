import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from supabase_multipart_abort_guard import evaluate  # noqa: E402


BASE = {
    "upload_failed": False,
    "abort_attempted": False,
    "abort_succeeded": False,
    "retried_under_new_key": False,
    "incomplete_uploads": 0,
    "staging_objects": 0,
    "unaccounted_object_present": False,
    "unaccounted_object_deleted": False,
}


class TestGuard(unittest.TestCase):
    def test_healthy(self):
        self.assertEqual(evaluate(BASE), [])

    def test_failure_without_abort(self):
        self.assertIn(
            "upload-failure-without-abort", evaluate({**BASE, "upload_failed": True})
        )

    def test_abort_failure_named(self):
        s = {**BASE, "upload_failed": True, "abort_attempted": True}
        self.assertIn("multipart-abort-failed", evaluate(s))

    def test_clean_abort_ok(self):
        s = {
            **BASE,
            "upload_failed": True,
            "abort_attempted": True,
            "abort_succeeded": True,
            "retried_under_new_key": True,
        }
        self.assertEqual(evaluate(s), [])

    def test_retry_without_abort_leaks(self):
        s = {**BASE, "upload_failed": True, "retried_under_new_key": True}
        self.assertIn("retry-without-abort-leaks-upload", evaluate(s))

    def test_incomplete_and_staging_residue(self):
        s = {**BASE, "incomplete_uploads": 6, "staging_objects": 1}
        self.assertIn("incomplete-multipart-uploads-present", evaluate(s))
        self.assertIn("staging-not-empty-between-runs", evaluate(s))

    def test_unaccounted_preserved_never_deleted(self):
        s = {**BASE, "unaccounted_object_present": True}
        self.assertIn("unaccounted-staging-object-preserve", evaluate(s))
        s2 = {**s, "unaccounted_object_deleted": True}
        self.assertIn("unaccounted-object-deleted", evaluate(s2))

    def test_malformed_fails_closed(self):
        self.assertEqual(
            evaluate({**BASE, "incomplete_uploads": -1}), ["malformed-staging-state"]
        )


if __name__ == "__main__":
    unittest.main()
