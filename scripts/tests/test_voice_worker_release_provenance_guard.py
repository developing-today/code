import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from voice_worker_release_provenance_guard import evaluate

OK = {
    "source_sha": "abc",
    "version": 3,
    "previous_version": 2,
    "rollback_version": 2,
    "secrets": {"TOKEN": "named-only"},
    "event": "release",
}


class T(unittest.TestCase):
    def test_clean_release(self):
        self.assertEqual(evaluate(dict(OK)), [])

    def test_missing_source_sha_named(self):
        d = dict(OK)
        del d["source_sha"]
        self.assertIn("release-without-source-sha", evaluate(d))

    def test_missing_version_named(self):
        d = dict(OK)
        del d["version"]
        self.assertIn("release-without-version", evaluate(d))

    def test_version_not_monotonic_named(self):
        self.assertIn("release-version-not-monotonic", evaluate(dict(OK, version=2)))

    def test_missing_rollback_named(self):
        d = dict(OK)
        del d["rollback_version"]
        self.assertIn("release-without-rollback-version", evaluate(d))

    def test_rollback_not_older_named(self):
        self.assertIn(
            "rollback-version-not-older", evaluate(dict(OK, rollback_version=3))
        )

    def test_secret_valued_named(self):
        d = dict(OK, secrets={"TOKEN": "actual-value"})
        self.assertIn("secret-valued-not-named:TOKEN", evaluate(d))

    def test_non_release_certified_named(self):
        d = dict(OK, event="push", certified=True)
        self.assertIn("non-release-event-certified", evaluate(d))


if __name__ == "__main__":
    unittest.main()
