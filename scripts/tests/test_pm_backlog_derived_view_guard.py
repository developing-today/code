import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_backlog_derived_view_guard import evaluate

OK = {
    "backlog_source": "derived-from-db-and-github",
    "markdown_is_generated_view": True,
    "hand_edits_source_of_truth": False,
    "consumer_shape_unchanged": True,
    "flipped": True,
    "p0_backup_legs_verified": True,
    "p1_schema_vetted": True,
    "derived_matches_hand_maintained": True,
    "regeneration_diff_empty": True,
    "flip_reversible": True,
    "hand_edit_after_flip": False,
    "file_path_retired": True,
    "db_path_verified": True,
    "big_bang_cutover": False,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_not_derived(self):
        self.assertIn(
            "backlog-not-derived", evaluate(dict(OK, backlog_source="hand-maintained"))
        )

    def test_not_view(self):
        self.assertIn(
            "markdown-not-a-view", evaluate(dict(OK, markdown_is_generated_view=False))
        )

    def test_hand_truth(self):
        self.assertIn(
            "hand-edits-still-source-of-truth",
            evaluate(dict(OK, hand_edits_source_of_truth=True)),
        )

    def test_shape(self):
        self.assertIn(
            "consumer-shape-changed", evaluate(dict(OK, consumer_shape_unchanged=False))
        )

    def test_flip_gates(self):
        self.assertIn(
            "flip-without-p0-backup-legs",
            evaluate(dict(OK, p0_backup_legs_verified=False)),
        )

    def test_flip_match(self):
        self.assertIn(
            "flip-before-derived-matches",
            evaluate(dict(OK, derived_matches_hand_maintained=False)),
        )

    def test_retired_early(self):
        self.assertIn(
            "file-path-retired-early", evaluate(dict(OK, db_path_verified=False))
        )


if __name__ == "__main__":
    unittest.main()
