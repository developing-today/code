import sys, unittest

sys.path.insert(0, "scripts")
from datetime import date, timedelta
from zstd_backup_leg_policy import (
    Copy,
    artifact_name,
    parse_artifact,
    verify_copy,
    landing_complete,
    retention_plan,
    watchdog_finding,
    TARGETS,
)

D = date(2026, 12, 24)
H = "b" * 64


class T(unittest.TestCase):
    def test_name_round_trip(self):
        self.assertEqual(parse_artifact(artifact_name(D)), D)

    def test_undated_and_impossible_names_rejected(self):
        self.assertIsNone(parse_artifact("opencode.db.zst"))
        self.assertIsNone(parse_artifact("opencode-2026-02-30.db.zst"))

    def test_verify_copy_clean_and_mismatch(self):
        good = Copy("drive", artifact_name(D), H, 10)
        self.assertEqual(verify_copy(good, H), [])
        self.assertTrue(verify_copy(good, "c" * 64))
        self.assertTrue(verify_copy(Copy("drive", artifact_name(D), H, 0), H))

    def test_landing_requires_both_targets(self):
        copies = [Copy(t, artifact_name(D), H, 10) for t in TARGETS]
        self.assertEqual(landing_complete(copies, H, D), [])
        findings = landing_complete(copies[:1], H, D)
        self.assertTrue(any("missing" in f for f in findings))

    def test_landing_wrong_day_and_duplicate(self):
        copies = [
            Copy("drive", artifact_name(D - timedelta(days=1)), H, 10),
            Copy("laptop-archive", artifact_name(D), H, 10),
            Copy("laptop-archive", artifact_name(D), H, 10),
        ]
        findings = landing_complete(copies, H, D)
        self.assertTrue(any("not for" in f for f in findings))
        self.assertTrue(any("duplicate" in f for f in findings))

    def test_retention_keeps_recent_expires_old(self):
        days = [D - timedelta(days=n) for n in range(400)]
        keep, expire = retention_plan(days, D)
        for n in range(7):
            self.assertIn(D - timedelta(days=n), keep)
        self.assertIn(D - timedelta(days=399), expire)
        self.assertLessEqual(len(keep), 7 + 4 + 12)
        self.assertEqual(sorted(keep + expire), sorted(set(days)))

    def test_retention_never_expires_future_and_watchdog(self):
        future = D + timedelta(days=3)
        keep, expire = retention_plan([future], D)
        self.assertEqual(keep, [future])
        self.assertEqual(expire, [])
        self.assertIsNone(watchdog_finding(D, D))
        self.assertIsNone(watchdog_finding(D - timedelta(days=1), D))
        self.assertTrue(watchdog_finding(D - timedelta(days=2), D))
        self.assertTrue(watchdog_finding(None, D))
        self.assertTrue(watchdog_finding(future, D))


if __name__ == "__main__":
    unittest.main()
