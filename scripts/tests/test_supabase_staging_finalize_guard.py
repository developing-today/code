import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from supabase_staging_finalize_guard import evaluate  # noqa: E402


BASE = {
    "upload_succeeded": True,
    "staging_object_present": False,
    "finalized_hash_named": True,
    "manifest_entry_present": True,
    "staging_removed": True,
    "manifest_sha_matches": True,
    "lifecycle_abort_days": 7,
    "stranded_object_present": False,
    "stranded_disposition": None,
    "stranded_deleted": False,
}


class TestGuard(unittest.TestCase):
    def test_finalized_success_healthy(self):
        self.assertEqual(evaluate(BASE), [])

    def test_success_must_finalize_or_remove(self):
        state = {
            **BASE,
            "finalized_hash_named": False,
            "manifest_entry_present": False,
            "staging_removed": False,
        }
        self.assertIn("success-without-finalize-or-remove", evaluate(state))

    def test_staging_empty_between_runs(self):
        self.assertIn(
            "staging-not-empty-after-success",
            evaluate({**BASE, "staging_object_present": True}),
        )

    def test_finalize_and_manifest_move_together(self):
        self.assertIn(
            "finalize-manifest-mismatch",
            evaluate({**BASE, "manifest_entry_present": False}),
        )

    def test_manifest_hash_must_match(self):
        self.assertIn(
            "manifest-hash-mismatch", evaluate({**BASE, "manifest_sha_matches": False})
        )

    def test_lifecycle_backstop_bounded(self):
        for days in (None, 0, 8, True, float("inf")):
            self.assertIn(
                "lifecycle-backstop-missing-or-too-long",
                evaluate({**BASE, "lifecycle_abort_days": days}),
            )

    def test_stranded_object_needs_disposition(self):
        self.assertIn(
            "stranded-object-undispositioned",
            evaluate({**BASE, "stranded_object_present": True}),
        )

    def test_stranded_delete_needs_disposition(self):
        self.assertIn(
            "stranded-object-deleted-without-disposition",
            evaluate({**BASE, "stranded_deleted": True}),
        )


if __name__ == "__main__":
    unittest.main()
