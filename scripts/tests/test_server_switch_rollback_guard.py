import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from server_switch_rollback_guard import check_switch_outcome

BEFORE = {
    "server": "a",
    "session_id": "s1",
    "identity": "drewry",
    "drafts": ["d1", "d2"],
}


class T(unittest.TestCase):
    def test_success_clean(self):
        after = dict(BEFORE, server="b", session_id="s2")
        self.assertEqual(
            check_switch_outcome(
                BEFORE, after, {"status": "success", "steps": ["reconnect"]}
            ),
            [],
        )

    def test_success_same_server(self):
        self.assertIn(
            "success-same-server",
            check_switch_outcome(BEFORE, BEFORE, {"status": "success", "steps": []}),
        )

    def test_success_lost_draft_and_identity(self):
        after = dict(BEFORE, server="b", identity="other", drafts=["d1"])
        f = check_switch_outcome(BEFORE, after, {"status": "success", "steps": []})
        self.assertIn("success-lost-draft:d2", f)
        self.assertIn("identity-changed-on-success", f)

    def test_failed_intact_clean(self):
        self.assertEqual(
            check_switch_outcome(
                BEFORE,
                BEFORE,
                {"status": "failed", "steps": ["rollback"], "error": "down"},
            ),
            [],
        )

    def test_failed_changed_state_named(self):
        after = dict(BEFORE, server="b", session_id="s9", drafts=[])
        f = check_switch_outcome(
            BEFORE, after, {"status": "failed", "steps": ["rollback"], "error": "down"}
        )
        for want in (
            "failed-changed-server",
            "failed-changed-session",
            "failed-lost-draft:d1",
            "failed-lost-draft:d2",
        ):
            self.assertIn(want, f)

    def test_rolled_back_incomplete(self):
        after = dict(BEFORE, server="b")
        f = check_switch_outcome(
            BEFORE,
            after,
            {"status": "rolled-back", "steps": ["rollback"], "error": "down"},
        )
        self.assertIn("rolled-back-changed-server", f)

    def test_partial_migration_and_missing_error(self):
        f = check_switch_outcome(
            BEFORE, BEFORE, {"status": "failed", "steps": ["reconnect", "asset-reload"]}
        )
        self.assertIn("partial-migration-no-rollback", f)
        self.assertIn("missing-error-on-failure", f)

    def test_unknown_status(self):
        self.assertEqual(
            check_switch_outcome(BEFORE, BEFORE, {"status": "?"}), ["unknown-status:?"]
        )


if __name__ == "__main__":
    unittest.main()
