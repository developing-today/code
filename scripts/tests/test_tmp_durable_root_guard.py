import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from tmp_durable_root_guard import evaluate  # noqa: E402


BASE = {
    "scratch_root": "/home/user/.local/share/opencode/worktrees",
    "tmp_root": "/tmp",
    "home_root": "/home/user",
    "root_is_symlink": False,
    "durable_work_present": True,
    "inventory_complete": True,
    "needed_items_moved": True,
    "cause_evidence": "fs_usage",
    "idle_days": 10,
    "os_temp_cleaner_days": 3,
}


class TestGuard(unittest.TestCase):
    def test_durable_home_root_healthy(self):
        self.assertEqual(evaluate(BASE), [])

    def test_durable_work_under_tmp_refused(self):
        self.assertIn(
            "durable-work-under-tmp",
            evaluate({**BASE, "scratch_root": "/tmp/opencode/worktrees"}),
        )

    def test_tmp_escape_via_dotdot_still_refused(self):
        self.assertIn(
            "durable-work-under-tmp",
            evaluate({**BASE, "scratch_root": "/tmp/opencode/../opencode"}),
        )

    def test_migration_needs_inventory_and_move(self):
        findings = evaluate(
            {
                **BASE,
                "scratch_root": "/tmp/opencode",
                "inventory_complete": False,
                "needed_items_moved": False,
            }
        )
        self.assertIn("migration-inventory-incomplete", findings)
        self.assertIn("needed-items-not-moved", findings)

    def test_cause_needs_evidence(self):
        self.assertIn(
            "deletion-cause-unproven", evaluate({**BASE, "cause_evidence": None})
        )

    def test_idle_tmp_work_at_cleaner_risk(self):
        self.assertIn(
            "idle-durable-work-at-cleaner-risk",
            evaluate({**BASE, "scratch_root": "/tmp/opencode"}),
        )

    def test_symlink_root_named(self):
        self.assertIn(
            "scratch-root-symlink-unresolved",
            evaluate({**BASE, "root_is_symlink": True}),
        )

    def test_malformed_root_and_age_fail_closed(self):
        self.assertEqual(
            evaluate({**BASE, "scratch_root": "relative"}), ["malformed-scratch-root"]
        )
        self.assertIn(
            "malformed-age-evidence", evaluate({**BASE, "idle_days": float("nan")})
        )


if __name__ == "__main__":
    unittest.main()
