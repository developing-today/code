import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_console_edge_offline_guard import decide, edge_mode, validate_edge_state


class T(unittest.TestCase):
    def test_mode_threshold(self):
        self.assertEqual(edge_mode(59), "laptop-owns")
        self.assertEqual(edge_mode(60), "edge-acts")
        self.assertEqual(edge_mode(None), "unknown")

    def test_reads_when_away(self):
        for a in ("board", "pull-requests", "ranked-issues", "prompts"):
            self.assertEqual(decide(a, 3600), "edge-now")

    def test_one_call_writes(self):
        for a in ("reply-prompt", "close-prompt", "comment", "rank-issue", "move-task"):
            self.assertEqual(decide(a, 3600), "edge-now")

    def test_no_split_brain(self):
        self.assertEqual(decide("comment", 5), "defer-to-laptop")
        self.assertEqual(decide("comment", None), "defer-to-laptop")

    def test_new_prompt_marked(self):
        self.assertEqual(
            decide("new-prompt", 3600), "file-issue-mark-enqueue-on-return"
        )

    def test_held_actions(self):
        for a in ("dispatch-session", "merge-pr", "enqueue-task"):
            self.assertEqual(decide(a, 3600), "hold-for-laptop")

    def test_unknown_refused(self):
        self.assertEqual(decide("wipe-db", 3600), "refuse-unknown-action")

    def test_state_findings(self):
        f = validate_edge_state(
            {
                "mode": "edge-acts",
                "laptop_age_s": 5,
                "serves_stale_state": True,
                "stale_age_labelled": False,
                "writes_queue_sql_directly": True,
                "held_actions_dropped": True,
            }
        )
        self.assertIn("edge-acting-while-laptop-fresh", f)
        self.assertIn("stale-state-without-age-label", f)
        self.assertIn("blind-queue-sql-write", f)
        self.assertIn("held-actions-dropped", f)
        self.assertEqual(
            validate_edge_state(
                {
                    "mode": "edge-acts",
                    "laptop_age_s": 300,
                    "serves_stale_state": True,
                    "stale_age_labelled": True,
                }
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
