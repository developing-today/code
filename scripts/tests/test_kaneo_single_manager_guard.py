import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from kaneo_single_manager_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_1(self):
        self.assertIn(
            "dual-manager-present", evaluate(dict(OK, **{"dual_manager_present": True}))
        )

    def test_2(self):
        self.assertIn(
            "kaneo-backup-unverified",
            evaluate(dict(OK, **{"kaneo_backup_verified": False})),
        )

    def test_3(self):
        self.assertIn(
            "kaneo-restore-unverified",
            evaluate(dict(OK, **{"kaneo_restore_verified": False})),
        )

    def test_4(self):
        self.assertIn(
            "cutover-before-backup",
            evaluate(dict(OK, **{"cutover_before_backup": True})),
        )

    def test_5(self):
        self.assertIn(
            "no-end-state-ruling",
            evaluate(dict(OK, **{"end_state_ruling_recorded": False})),
        )

    def test_6(self):
        self.assertIn(
            "manager-layout-undocumented",
            evaluate(dict(OK, **{"manager_layout_documented": False})),
        )

    def test_7(self):
        self.assertIn(
            "docs-drift-from-live-layout",
            evaluate(dict(OK, **{"docs_match_live_layout": False})),
        )


if __name__ == "__main__":
    unittest.main()
