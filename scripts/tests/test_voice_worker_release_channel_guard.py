import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from voice_worker_release_channel_guard import validate_promotion

D, R, X = "sha256:" + "a" * 64, "sha256:" + "b" * 64, "sha256:" + "c" * 64


def rec(**kw):
    r = {
        "staging_digest": D,
        "promoted_digest": D,
        "rollback_digest": R,
        "staging_smoke_passed": True,
        "version": "1.4.0",
        "previous_version": "1.3.9",
        "channel": "production",
    }
    r.update(kw)
    return r


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_promotion(rec()), [])

    def test_rebuilt_not_promoted(self):
        self.assertTrue(
            any("rebuilt" in e for e in validate_promotion(rec(promoted_digest=X)))
        )

    def test_smoke_required(self):
        self.assertTrue(
            any(
                "smoke" in e
                for e in validate_promotion(rec(staging_smoke_passed=False))
            )
        )

    def test_version_must_advance(self):
        self.assertTrue(
            any(
                "does not advance" in e
                for e in validate_promotion(rec(version="1.3.9"))
            )
        )
        self.assertTrue(
            any(
                "does not advance" in e
                for e in validate_promotion(rec(version="1.3.8"))
            )
        )

    def test_bad_digest(self):
        self.assertTrue(
            any(
                "not a sha256" in e
                for e in validate_promotion(rec(staging_digest="latest"))
            )
        )

    def test_rollback_equals_promoted(self):
        self.assertTrue(
            any(
                "equals promoted" in e
                for e in validate_promotion(rec(rollback_digest=D))
            )
        )

    def test_missing_rollback(self):
        self.assertTrue(
            any(
                "rollback_digest" in e
                for e in validate_promotion(rec(rollback_digest=""))
            )
        )

    def test_bad_channel_and_version(self):
        self.assertTrue(
            any("channel" in e for e in validate_promotion(rec(channel="prod")))
        )
        self.assertTrue(
            any("version is not" in e for e in validate_promotion(rec(version="v1")))
        )


if __name__ == "__main__":
    unittest.main()
