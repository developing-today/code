import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from queue_cutover_rollback_readiness_guard import validate_rollback

GOOD = {
    "rollback_trigger": "evidence red twice",
    "rollback_owner": "felix",
    "soak_days": 3,
    "legacy_retained": True,
    "legacy_deleted": False,
    "evidence_green": False,
    "cutover_complete": False,
    "rollback_rehearsed": True,
    "rehearsal_age_days": 2,
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_rollback(GOOD), [])

    def test_trigger_and_owner_required(self):
        e = validate_rollback(dict(GOOD, rollback_trigger=" ", rollback_owner=""))
        self.assertTrue(any("trigger" in x for x in e))
        self.assertTrue(any("owner" in x for x in e))

    def test_legacy_unaccounted(self):
        e = validate_rollback(dict(GOOD, legacy_retained=False))
        self.assertTrue(any("unaccounted" in x for x in e))

    def test_legacy_both(self):
        e = validate_rollback(
            dict(GOOD, legacy_deleted=True, soak_days=9, evidence_green=True)
        )
        self.assertTrue(any("both retained and deleted" in x for x in e))

    def test_delete_before_soak(self):
        e = validate_rollback(
            dict(GOOD, legacy_retained=False, legacy_deleted=True, evidence_green=True)
        )
        self.assertTrue(any("soak" in x for x in e))

    def test_delete_without_green(self):
        e = validate_rollback(
            dict(GOOD, legacy_retained=False, legacy_deleted=True, soak_days=9)
        )
        self.assertTrue(any("without green" in x for x in e))

    def test_complete_needs_fresh_rehearsal(self):
        e = validate_rollback(
            dict(
                GOOD,
                cutover_complete=True,
                rollback_rehearsed=False,
                rehearsal_age_days=99,
            )
        )
        self.assertTrue(any("without rollback rehearsal" in x for x in e))
        self.assertTrue(any("freshness" in x for x in e))

    def test_dual_write_unproven_and_bad_soak(self):
        e = validate_rollback(dict(GOOD, dual_write_claimed=True, soak_days=-1))
        self.assertTrue(any("dual-write" in x for x in e))
        self.assertTrue(any("soak_days" in x for x in e))


if __name__ == "__main__":
    unittest.main()
