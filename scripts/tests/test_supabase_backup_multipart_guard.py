import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from supabase_backup_multipart_guard import evaluate

OK = {
    "multipart_uploads": [
        {"id": "u1", "state": "completed", "parts": 3, "age_hours": 1}
    ],
    "abort_after_hours": 24,
    "staging_objects": ["a"],
    "manifest_objects": ["a"],
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_uploads_unknown(self):
        self.assertIn(
            "multipart-uploads-unknown", evaluate(dict(OK, multipart_uploads=None))
        )

    def test_stale_incomplete(self):
        self.assertIn(
            "multipart-upload-stale",
            evaluate(
                dict(
                    OK,
                    multipart_uploads=[
                        {"id": "u2", "state": "incomplete", "age_hours": 72}
                    ],
                )
            ),
        )

    def test_age_unknown(self):
        self.assertIn(
            "multipart-upload-age-unknown",
            evaluate(dict(OK, multipart_uploads=[{"id": "u2", "state": "incomplete"}])),
        )

    def test_completed_missing_parts(self):
        self.assertIn(
            "completed-upload-missing-parts",
            evaluate(
                dict(
                    OK,
                    multipart_uploads=[{"id": "u3", "state": "completed", "parts": 0}],
                )
            ),
        )

    def test_duplicate_id(self):
        self.assertIn(
            "duplicate-upload-id",
            evaluate(
                dict(
                    OK,
                    multipart_uploads=[
                        {"id": "u1", "state": "completed", "parts": 1},
                        {"id": "u1", "state": "completed", "parts": 1},
                    ],
                )
            ),
        )

    def test_abort_policy_missing(self):
        self.assertIn(
            "abort-policy-missing", evaluate(dict(OK, abort_after_hours=None))
        )

    def test_reconcile_gaps(self):
        self.assertIn(
            "staging-object-unreconciled",
            evaluate(dict(OK, staging_objects=["a", "b"])),
        )
        self.assertIn(
            "manifest-object-missing", evaluate(dict(OK, manifest_objects=["a", "b"]))
        )
        self.assertIn(
            "staging-reconcile-unknown", evaluate(dict(OK, staging_objects=None))
        )


if __name__ == "__main__":
    unittest.main()
