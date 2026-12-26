import sys, unittest

sys.path.insert(0, "scripts")
from openclaw_channel_verification_guard import Verification, validate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate([Verification("x")]), [])

    def test_bad_0_channels(self):
        self.assertTrue(validate([Verification("x", channels=("telegram",))]))

    def test_bad_1_heartbeat_delivered(self):
        self.assertTrue(validate([Verification("x", heartbeat_delivered=False)]))

    def test_bad_2_heartbeat_channel_connected(self):
        self.assertTrue(
            validate([Verification("x", heartbeat_channel_connected=False)])
        )

    def test_bad_3_manual_steps_recorded(self):
        self.assertTrue(validate([Verification("x", manual_steps_recorded=False)]))

    def test_bad_4_single_leg_closes_all(self):
        self.assertTrue(validate([Verification("x", single_leg_closes_all=True)]))

    def test_bad_5_channels2(self):
        self.assertTrue(validate([Verification("x", channels=())]))

    def test_bad_6_heartbeat2(self):
        self.assertTrue(
            validate(
                [
                    Verification(
                        "x",
                        heartbeat_delivered=False,
                        heartbeat_channel_connected=False,
                    )
                ]
            )
        )


if __name__ == "__main__":
    unittest.main()
