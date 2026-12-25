import sys, unittest

sys.path.insert(0, "scripts")
from monitor_digest import Task, Issue, divergences, digest


class T(unittest.TestCase):
    def test_claimed_unlabelled(self):
        f = divergences([Task(1, 10, "claimed")], [Issue(10)], now=0)
        self.assertIn(("claimed-but-unlabelled", 1, 10), f)

    def test_labelled_no_live_task(self):
        f = divergences([], [Issue(10, ("queue/queued",))], now=0)
        self.assertIn(("labelled-but-no-live-task", 0, 10), f)

    def test_expired_lease_and_park(self):
        f = divergences(
            [
                Task(1, 10, "claimed", lease_expires=5),
                Task(2, 11, "parked", park_expires=5),
            ],
            [Issue(10, ("work/x",)), Issue(11)],
            now=10,
        )
        kinds = {k for k, _, _ in f}
        self.assertTrue({"expired-lease-still-claimed", "expired-park"} <= kinds)

    def test_pr_done_and_issue_closed(self):
        f = divergences(
            [Task(1, 10, "claimed", pr_state="merged", issue_open=False)],
            [Issue(10, ("work/x",))],
            now=0,
        )
        kinds = {k for k, _, _ in f}
        self.assertTrue({"pr-done-task-open", "issue-closed-task-open"} <= kinds)

    def test_dead_in_queue(self):
        f = divergences(
            [Task(1, 10, "queued", attempts=3, max_attempts=3)], [Issue(10)], now=0
        )
        self.assertIn(("dead-in-queue", 1, 10), f)

    def test_stale_snapshot_refused(self):
        d = digest([], [], generated_at=0, run_started_at=100, now=100)
        self.assertEqual(d["verdict"], "refuse")

    def test_fresh_digest_ok_and_bounded_sample(self):
        d = digest(
            [],
            [Issue(n) for n in range(50)],
            generated_at=100,
            run_started_at=100,
            now=100,
        )
        self.assertEqual(d["verdict"], "ok")
        self.assertEqual(len(d["unenriched_sample"]), 20)

    def test_work_without_fresh_note(self):
        f = divergences(
            [Task(1, 10, "running")], [Issue(10, ("work/x",), fresh_note=False)], now=0
        )
        self.assertIn(("work-without-fresh-note", 1, 10), f)


if __name__ == "__main__":
    unittest.main()
