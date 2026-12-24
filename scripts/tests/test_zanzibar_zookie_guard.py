import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from zanzibar_zookie_guard import audit


def check(**kw):
    c = {"name": "doc", "decision": "allow", "snapshot_ts": 120, "zookie_ts": 100}
    c.update(kw)
    return c


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual([], audit([check()]))

    def test_new_enemy_allow(self):
        f = audit([check(snapshot_ts=90)])
        self.assertTrue(any("new-enemy" in x for x in f))

    def test_stale_deny_is_safe(self):
        self.assertEqual([], audit([check(snapshot_ts=90, decision="deny")]))

    def test_zookie_without_snapshot(self):
        f = audit([check(snapshot_ts=None)])
        self.assertTrue(any("unverified" in x for x in f))

    def test_bad_timestamps(self):
        self.assertTrue(audit([check(zookie_ts=-1)]))
        self.assertTrue(audit([check(snapshot_ts="now")]))

    def test_lock_unbounded(self):
        f = audit([check(lock_tuple={"outcome": "committed"})])
        self.assertTrue(any("max_retries" in x for x in f))

    def test_lock_conflict_committed_anyway(self):
        f = audit(
            [
                check(
                    lock_tuple={
                        "outcome": "conflict",
                        "max_retries": 3,
                        "committed_anyway": True,
                    }
                )
            ]
        )
        self.assertTrue(any("committed anyway" in x for x in f))

    def test_lock_retry_budget_and_version(self):
        f = audit(
            [
                check(
                    lock_tuple={
                        "outcome": "committed",
                        "retries": 9,
                        "max_retries": 3,
                        "expected_version": 7,
                        "actual_version": 8,
                    }
                )
            ]
        )
        self.assertTrue(any("exceed budget" in x for x in f))
        self.assertTrue(any("expecting 7" in x for x in f))
        self.assertTrue(audit([]))


if __name__ == "__main__":
    unittest.main()
