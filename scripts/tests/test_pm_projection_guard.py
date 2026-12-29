import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from pm_projection_guard import (
    ProjectionError,
    check_edge,
    check_field_write,
    check_operation,
    is_ready,
    validate_board_item,
)


class PmProjectionGuardTest(unittest.TestCase):
    def test_only_orchestrator_writes_fields(self):
        self.assertTrue(check_field_write("orchestrator", "Status"))
        with self.assertRaises(ProjectionError):
            check_field_write("board", "Status")

    def test_ready_requires_high_prepared_owner(self):
        self.assertTrue(
            is_ready({"priority": "critical", "prepared": True, "owner": "a"})
        )
        self.assertFalse(
            is_ready({"priority": "high", "prepared": False, "owner": "a"})
        )
        self.assertFalse(
            is_ready({"priority": "high", "prepared": True, "owner": None})
        )

    def test_ready_state_enforced_on_board(self):
        with self.assertRaises(ProjectionError):
            validate_board_item(
                {"state": "ready", "priority": "low", "prepared": True, "owner": "a"}
            )

    def test_unknown_state_refused(self):
        with self.assertRaises(ProjectionError):
            validate_board_item({"state": "doing"})

    def test_claimed_shows_agent_and_session(self):
        with self.assertRaises(ProjectionError):
            validate_board_item(
                {"state": "in_progress", "claimed": True, "agent": "felix"}
            )
        self.assertTrue(
            validate_board_item(
                {
                    "state": "in_progress",
                    "claimed": True,
                    "agent": "felix",
                    "session": "s1",
                }
            )
        )

    def test_parked_retains_recovery_fields(self):
        with self.assertRaises(ProjectionError):
            validate_board_item({"state": "parked", "last_worker": "l"})
        self.assertTrue(
            validate_board_item(
                {
                    "state": "blocked",
                    "last_worker": "l",
                    "checkpoint": "c",
                    "reason": "r",
                    "next_note": "n",
                    "blockers": [1],
                }
            )
        )

    def test_hierarchy_distinct_from_dependency(self):
        self.assertTrue(check_edge("parent_of", 1, 2))
        with self.assertRaises(ProjectionError):
            check_edge("blocked_by", 1, 2, existing=[("parent_of", 1, 2)])

    def test_operation_states_and_confirmation(self):
        with self.assertRaises(ProjectionError):
            check_operation("direct_dispatch", "accepted")
        with self.assertRaises(ProjectionError):
            check_operation("search", "verified_complete", verified=False)
        self.assertTrue(
            check_operation(
                "direct_dispatch", "verified_complete", confirmed=True, verified=True
            )
        )


if __name__ == "__main__":
    unittest.main()
