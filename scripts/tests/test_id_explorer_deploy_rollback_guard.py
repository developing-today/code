import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_explorer_deploy_rollback_guard import validate_deploy


def rec(**kw):
    r = {
        "deploy_sha": "abc",
        "previous_sha": "def",
        "previous_artifact_retained": True,
        "previous_verified": True,
        "rollback_target_sha": "def",
        "health_check": {"status": "pass", "checked_after_deploy": True},
        "automatic_rollback": True,
        "rollback_trigger": "health-fail",
    }
    r.update(kw)
    return r


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_deploy(rec()), [])

    def test_noop_deploy(self):
        self.assertTrue(
            any("no-op" in e for e in validate_deploy(rec(deploy_sha="def")))
        )

    def test_artifact_not_retained(self):
        self.assertTrue(
            any(
                "not retained" in e
                for e in validate_deploy(rec(previous_artifact_retained=False))
            )
        )

    def test_unverified_rollback_target(self):
        self.assertTrue(
            any(
                "never verified" in e
                for e in validate_deploy(rec(previous_verified=False))
            )
        )

    def test_wrong_rollback_target(self):
        self.assertTrue(
            any(
                "not the previous" in e
                for e in validate_deploy(rec(rollback_target_sha="zzz"))
            )
        )

    def test_missing_health_check(self):
        self.assertTrue(
            any("health check" in e for e in validate_deploy(rec(health_check={})))
        )

    def test_failed_health_silent(self):
        r = rec(health_check={"status": "fail", "checked_after_deploy": True})
        self.assertTrue(any("neither rollback" in e for e in validate_deploy(r)))
        r["rollback_executed"] = True
        self.assertEqual(validate_deploy(r), [])

    def test_manual_rollback_needs_owner(self):
        r = rec(automatic_rollback=False)
        self.assertTrue(any("owner" in e for e in validate_deploy(r)))
        r["rollback_owner"] = "felix"
        self.assertEqual(validate_deploy(r), [])


if __name__ == "__main__":
    unittest.main()
