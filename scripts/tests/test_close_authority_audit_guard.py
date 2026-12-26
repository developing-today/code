import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from close_authority_audit_guard import validate_close_event

E = {
    "closed_by": "felix-verified",
    "reason_recorded": True,
    "trigger": "verified_completion",
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate_close_event(E), [])

    def test_unauthorized_closer_refused(self):
        self.assertTrue(validate_close_event(dict(E, closed_by="kaneo-sync")))

    def test_reason_required(self):
        self.assertTrue(validate_close_event(dict(E, reason_recorded=False)))

    def test_board_move_never_closes(self):
        self.assertTrue(validate_close_event(dict(E, trigger="board_column_move")))

    def test_label_sync_never_closes(self):
        self.assertTrue(validate_close_event(dict(E, trigger="status_label_sync")))

    def test_queue_terminal_never_closes(self):
        self.assertTrue(validate_close_event(dict(E, trigger="queue_row_terminal")))

    def test_refs_only_never_closes(self):
        self.assertTrue(validate_close_event(dict(E, trigger="refs_only_pr_merge")))

    def test_reopen_never_suppressed(self):
        self.assertTrue(validate_close_event(dict(E, reopen_suppressed=True)))


if __name__ == "__main__":
    unittest.main()
