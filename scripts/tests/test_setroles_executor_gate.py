import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from setroles_executor_gate import setroles_step, validate_role_config

CFG = {"version": 1, "roles": {"admin": ["a"], "member": ["b"]}}


class T(unittest.TestCase):
    def test_plan_report_only(self):
        self.assertEqual(
            setroles_step(CFG, phase="plan", admin_role_path_landed=False)["action"],
            "report_only",
        )

    def test_diff_report_only(self):
        self.assertEqual(
            setroles_step(CFG, phase="diff", admin_role_path_landed=False)["action"],
            "report_only",
        )

    def test_apply_refused_pre_admin(self):
        self.assertEqual(
            setroles_step(CFG, phase="apply", admin_role_path_landed=False)["action"],
            "refuse",
        )

    def test_apply_executes_post_admin(self):
        self.assertEqual(
            setroles_step(CFG, phase="apply", admin_role_path_landed=True)["action"],
            "execute",
        )

    def test_bad_version(self):
        self.assertTrue(validate_role_config({"version": 99, "roles": {"x": ["a"]}}))

    def test_duplicate_members(self):
        self.assertTrue(
            validate_role_config({"version": 1, "roles": {"x": ["a", "a"]}})
        )

    def test_unknown_phase_refused(self):
        self.assertEqual(
            setroles_step(CFG, phase="destroy", admin_role_path_landed=True)["action"],
            "refuse",
        )


if __name__ == "__main__":
    unittest.main()
