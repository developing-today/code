import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from keyring_unlock_state_guard import KeyringState, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([KeyringState("amd-6")]), [])

    def test_negative_duration(self):
        self.assertTrue(validate([KeyringState("amd-6", locked_hours=-1)]))

    def test_locked_no_consumers(self):
        self.assertTrue(
            validate([KeyringState("amd-6", locked=True, reported_healthy=False)])
        )

    def test_locked_long_no_alert(self):
        self.assertTrue(
            validate(
                [
                    KeyringState(
                        "amd-6",
                        locked=True,
                        locked_hours=3,
                        blocked_consumers=("agy",),
                        reported_healthy=False,
                    )
                ]
            )
        )

    def test_locked_alerted_ok(self):
        self.assertEqual(
            validate(
                [
                    KeyringState(
                        "amd-6",
                        locked=True,
                        locked_hours=3,
                        blocked_consumers=("agy",),
                        alerted=True,
                        reported_healthy=False,
                    )
                ]
            ),
            [],
        )

    def test_locked_no_path(self):
        self.assertTrue(
            validate(
                [
                    KeyringState(
                        "amd-6",
                        locked=True,
                        blocked_consumers=("agy",),
                        manual_unlock_path="",
                        reported_healthy=False,
                    )
                ]
            )
        )

    def test_plaintext_auto_unlock(self):
        self.assertTrue(validate([KeyringState("amd-6", auto_unlock_plaintext=True)]))

    def test_unlocked_no_probe_false_healthy_duplicate(self):
        self.assertTrue(validate([KeyringState("amd-6", recovery_probe_passed=False)]))
        self.assertTrue(
            validate([KeyringState("amd-6", locked=True, blocked_consumers=("agy",))])
        )
        self.assertTrue(validate([KeyringState("amd-6"), KeyringState("amd-6")]))


if __name__ == "__main__":
    unittest.main()
