import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from org_run_concurrency_guard import validate_runs


def run(rid=1, head="a" * 40, state="running", **kw):
    d = {
        "run_id": rid,
        "workflow": "fleet-command",
        "head_sha": head,
        "concurrency_group": "g1",
        "state": state,
        "cancel_in_progress": False,
    }
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_runs([run(), run(2, "b" * 40, "queued")]), [])

    def test_missing_group(self):
        self.assertTrue(
            any(
                "without concurrency group" in x
                for x in validate_runs([run(concurrency_group="")])
            )
        )

    def test_same_head_twice_running(self):
        e = validate_runs([run(), run(2)])
        self.assertTrue(any("both running head" in x for x in e))

    def test_parallel_bound(self):
        e = validate_runs([run(), run(2, "b" * 40)])
        self.assertTrue(any("over bound 1" in x for x in e))

    def test_queue_bound(self):
        e = validate_runs([run(i, "b" * 40, "queued") for i in range(1, 8)])
        self.assertTrue(any("queued, over bound" in x for x in e))

    def test_deploy_cancel_in_progress(self):
        e = validate_runs([run(workflow="id-explorer deploy", cancel_in_progress=True)])
        self.assertTrue(any("must not cancel" in x for x in e))

    def test_superseded_still_running(self):
        e = validate_runs([run(superseded_by=99)])
        self.assertTrue(any("still running" in x for x in e))

    def test_duplicate_id_and_unknown_state(self):
        e = validate_runs([run(), run(1, "b" * 40, "weird")])
        self.assertTrue(any("duplicate run_id" in x for x in e))
        self.assertTrue(any("unknown state" in x for x in e))


if __name__ == "__main__":
    unittest.main()
