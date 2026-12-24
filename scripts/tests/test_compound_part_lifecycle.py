import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compound_part_lifecycle import (LifecycleError, negotiate_focus,
                                     resolve_shortcut, restart_decision,
                                     transition)

class T(unittest.TestCase):
    def test_lifecycle_happy_path(self):
        self.assertEqual(transition("created", "start"), "running")
        self.assertEqual(transition("running", "suspend"), "suspended")
        self.assertEqual(transition("suspended", "resume"), "running")
    def test_illegal_transition_refused(self):
        with self.assertRaises(LifecycleError):
            transition("stopped", "start")
    def test_restart_budget_quarantines(self):
        d = restart_decision([0, 10, 20], 30)
        self.assertEqual(d["action"], "quarantine")
        self.assertEqual(d["siblings"], "keep-running")
    def test_old_faults_age_out_of_window(self):
        self.assertEqual(restart_decision([0, 10, 20], 3600)["action"],
                         "restart")
    def test_focus_exactly_one_running_part(self):
        parts = [{"id": "a", "state": "running", "focused": True},
                 {"id": "b", "state": "running"}]
        self.assertEqual(negotiate_focus(parts, "b"),
                         {"focus": "b", "granted": True})
    def test_focus_refused_for_non_running(self):
        parts = [{"id": "a", "state": "running", "focused": True},
                 {"id": "b", "state": "faulted"}]
        self.assertEqual(negotiate_focus(parts, "b"),
                         {"focus": "a", "granted": False})
    def test_global_shortcut_wins(self):
        self.assertEqual(
            resolve_shortcut("ctrl+k", {"ctrl+k": "palette"},
                             {"ctrl+k": "part"}),
            {"scope": "global", "command": "palette"})
        self.assertIsNone(resolve_shortcut("ctrl+z", {}, {}))

if __name__ == "__main__":
    unittest.main()
