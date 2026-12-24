import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from queue_telemetry_rollup_guard import evaluate  # noqa: E402


BASE = {
    "events_list_available": True,
    "total_completions": 4,
    "stamped_completions": 3,
    "adoption_share_reported": 0.75,
    "per_pool_cells": 2,
    "per_effort_cells": 2,
    "backfill_claimed_for_null_events": False,
    "window_complete": True,
}


class TestGuard(unittest.TestCase):
    def test_complete_rollup_healthy(self):
        self.assertEqual(evaluate(BASE), [])

    def test_events_list_must_be_served(self):
        self.assertIn(
            "cross-task-events-list-unavailable",
            evaluate({**BASE, "events_list_available": False}),
        )

    def test_empty_window_is_unmeasurable(self):
        state = {
            **BASE,
            "total_completions": 0,
            "stamped_completions": 0,
            "adoption_share_reported": 1.0,
            "per_pool_cells": 0,
            "per_effort_cells": 0,
        }
        self.assertIn("empty-window-reported-as-adopted", evaluate(state))

    def test_share_must_match_counts(self):
        self.assertIn(
            "adoption-share-mismatch",
            evaluate({**BASE, "adoption_share_reported": 1.0}),
        )

    def test_partial_window_share_named(self):
        self.assertIn(
            "partial-window-adoption-share",
            evaluate({**BASE, "window_complete": False}),
        )

    def test_stamped_completions_need_cells(self):
        self.assertIn(
            "stamped-completions-without-rollup-cells",
            evaluate({**BASE, "per_effort_cells": 0}),
        )

    def test_null_events_cannot_be_backfilled(self):
        self.assertIn(
            "null-events-backfill-claimed",
            evaluate({**BASE, "backfill_claimed_for_null_events": True}),
        )

    def test_malformed_counts_fail_closed(self):
        for state in (
            {**BASE, "stamped_completions": 5},
            {**BASE, "total_completions": True},
            {**BASE, "per_pool_cells": -1},
        ):
            self.assertEqual(evaluate(state), ["malformed-rollup-counts"])


if __name__ == "__main__":
    unittest.main()
