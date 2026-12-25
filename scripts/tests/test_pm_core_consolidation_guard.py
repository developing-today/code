import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_core_consolidation_guard import audit, may_cutover, MERGED

GOOD = {
    "members": list(MERGED),
    "processes": 1,
    "timers": "internal",
    "projector_db_disposable": True,
    "projector_read": "in-process",
    "rollback": "redeploy separate units",
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit(GOOD), [])

    def test_cutover(self):
        self.assertTrue(may_cutover(GOOD)[0])

    def test_missing(self):
        self.assertTrue(
            any("projector" in f for f in audit(dict(GOOD, members=list(MERGED)[:-1])))
        )

    def test_dispatch_separate(self):
        self.assertTrue(
            any(
                "separate" in f
                for f in audit(dict(GOOD, members=list(MERGED) + ["pm-dispatch"]))
            )
        )

    def test_one_process(self):
        self.assertTrue(audit(dict(GOOD, processes=2)))

    def test_timers_internal(self):
        self.assertTrue(audit(dict(GOOD, timers="external")))

    def test_db_disposable(self):
        self.assertTrue(audit(dict(GOOD, projector_db_disposable=False)))

    def test_http_read_and_rollback(self):
        self.assertEqual(
            len(audit(dict(GOOD, projector_read="http", rollback=None))), 2
        )


if __name__ == "__main__":
    unittest.main()
