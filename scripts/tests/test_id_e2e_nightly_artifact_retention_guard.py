import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_e2e_nightly_artifact_retention_guard import validate_retention

H = "a" * 40
RUN = {"run_id": 42, "head_sha": H, "conclusion": "failure", "triaged": True}


def art(name, kind, **kw):
    d = {
        "name": name,
        "kind": kind,
        "run_id": 42,
        "head_sha": H,
        "retention_days": 14,
        "days_until_expiry": 13,
    }
    d.update(kw)
    return d


GOOD = [art("logs", "log"), art("trace", "trace")]


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_retention(RUN, GOOD), [])

    def test_failed_no_artifacts(self):
        self.assertTrue(any("no artifacts" in x for x in validate_retention(RUN, [])))

    def test_unbound_run(self):
        e = validate_retention(RUN, [art("logs", "log", run_id=9), art("t", "trace")])
        self.assertTrue(any("not bound to run" in x for x in e))

    def test_unbound_head(self):
        e = validate_retention(
            RUN, [art("logs", "log", head_sha="b" * 40), art("t", "trace")]
        )
        self.assertTrue(any("not bound to head" in x for x in e))

    def test_retention_floor_and_bound(self):
        e = validate_retention(
            RUN,
            [
                art("logs", "log", retention_days=1),
                art("t", "trace", retention_days=365),
            ],
        )
        self.assertTrue(any("floor" in x for x in e))
        self.assertTrue(any("bound" in x for x in e))

    def test_expired_and_expiring_untriaged(self):
        e = validate_retention(
            RUN, [art("logs", "log", days_until_expiry=-1), art("t", "trace")]
        )
        self.assertTrue(any("already expired" in x for x in e))
        run = dict(RUN, triaged=False)
        e = validate_retention(
            run, [art("logs", "log", days_until_expiry=1), art("t", "trace")]
        )
        self.assertTrue(any("before triage" in x for x in e))

    def test_missing_kinds(self):
        e = validate_retention(RUN, [art("x", "other")])
        self.assertTrue(any("no log" in x for x in e))
        self.assertTrue(any("trace/screenshot" in x for x in e))

    def test_bad_run_and_duplicate(self):
        e = validate_retention(
            {"run_id": 0, "head_sha": "zz", "conclusion": "failure"},
            [art("logs", "log"), art("logs", "trace")],
        )
        self.assertTrue(any("positive int" in x for x in e))
        self.assertTrue(any("duplicate" in x for x in e))


if __name__ == "__main__":
    unittest.main()
