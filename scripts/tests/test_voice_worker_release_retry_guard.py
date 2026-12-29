import sys, unittest

sys.path.insert(0, "scripts")
from voice_worker_release_retry_guard import validate, GOOD


class T(unittest.TestCase):
    def test_attempts_bounded(self):
        r = dict(GOOD)
        r["attempts"] = 9
        self.assertIn("attempts_bounded", validate(r))

    def test_permission_not_retried(self):
        r = dict(GOOD)
        r["permission_error_retried"] = True
        self.assertIn("permission_not_retried", validate(r))

    def test_tag_idempotent(self):
        r = dict(GOOD)
        r["tag_idempotent"] = False
        self.assertIn("tag_idempotent", validate(r))

    def test_digest_bound(self):
        r = dict(GOOD)
        r["digest_bound"] = False
        self.assertIn("digest_bound", validate(r))

    def test_backoff_recorded(self):
        r = dict(GOOD)
        r["backoff_seconds"] = 0
        self.assertIn("backoff_recorded", validate(r))

    def test_evidence_linked(self):
        r = dict(GOOD)
        r["evidence_url"] = "http://x"
        self.assertIn("evidence_linked", validate(r))

    def test_partial_not_published(self):
        r = dict(GOOD)
        r["partial_published"] = True
        self.assertIn("partial_not_published", validate(r))

    def test_failure_named(self):
        r = dict(GOOD)
        r["failure_kind"] = "unknown"
        self.assertIn("failure_named", validate(r))


if __name__ == "__main__":
    unittest.main()
