import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from rebuild_session_guard import decide

S = lambda **kw: {"id": 8, "class": "user", "type": "wayland", "active": True, **kw}


class T(unittest.TestCase):
    def test_no_sessions_switches(self):
        self.assertEqual(decide([])["action"], "switch")

    def test_active_blocks(self):
        self.assertEqual(decide([S()])["action"], "defer")

    def test_locked_idle_still_blocks(self):
        self.assertEqual(decide([S(idle=True, locked=True)])["action"], "defer")

    def test_inactive_ok(self):
        self.assertEqual(decide([S(active=False)])["action"], "switch")

    def test_system_class_ok(self):
        self.assertEqual(decide([S(**{"class": "manager"})])["action"], "switch")

    def test_escalates_after_three(self):
        self.assertEqual(decide([S()], 2)["action"], "defer-escalate")

    def test_malformed_refuses(self):
        self.assertEqual(decide("x")["action"], "refuse")

    def test_blocker_named(self):
        self.assertIn("8", decide([S()], 5)["reason"])


if __name__ == "__main__":
    unittest.main()
