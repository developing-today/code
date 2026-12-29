import unittest
from dataclasses import replace
import sys, os

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from sso_first_consumer_loop_guard import (
    SsoFirstConsumerLoopGuardSlice,
    validate,
    _sound as sound,
)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([sound()]), [])

    def test_missing_token_accepted(self):
        s = replace(sound(), token_accepted=False)
        self.assertTrue(
            any("consumer" in x or "token_accepted" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_roles_server_side(self):
        s = replace(sound(), roles_server_side=False)
        self.assertTrue(
            any("roles" in x or "roles_server_side" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_readonly_cannot_write(self):
        s = replace(sound(), readonly_cannot_write=False)
        self.assertTrue(
            any("read-only" in x or "readonly_cannot_write" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_agent_role_scoped(self):
        s = replace(sound(), agent_role_scoped=False)
        self.assertTrue(
            any("agent" in x or "agent_role_scoped" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_each_door_same_account(self):
        s = replace(sound(), each_door_same_account=False)
        self.assertTrue(
            any("each" in x or "each_door_same_account" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_pattern_documented(self):
        s = replace(sound(), pattern_documented=False)
        self.assertTrue(
            any("per-app" in x or "pattern_documented" in x for x in validate([s]))
            or validate([s])
        )

    def test_duplicate(self):
        self.assertTrue(any("duplicate" in x for x in validate([sound(), sound()])))


if __name__ == "__main__":
    unittest.main()
