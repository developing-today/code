import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from conductor_identity_enrollment_guard import ConductorIdentity, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([ConductorIdentity("amd-6")]), [])

    def test_no_identity(self):
        self.assertTrue(
            validate(
                [
                    ConductorIdentity(
                        "amd-6",
                        identity="",
                        dispatched=False,
                        withhold_reason="no identity",
                    )
                ]
            )
        )

    def test_operator_identity(self):
        self.assertTrue(validate([ConductorIdentity("amd-6", identity="felix")]))

    def test_dispatch_unenrolled(self):
        self.assertTrue(
            validate(
                [
                    ConductorIdentity(
                        "amd-6", enrolled=False, withhold_reason="unenrolled"
                    )
                ]
            )
        )

    def test_dispatch_unverified(self):
        self.assertTrue(validate([ConductorIdentity("amd-6", doctor_verified=False)]))

    def test_enrolled_unbound(self):
        self.assertTrue(validate([ConductorIdentity("amd-6", bound_task="")]))

    def test_withheld_no_reason(self):
        self.assertTrue(validate([ConductorIdentity("amd-6", dispatched=False)]))

    def test_unenrolled_unnamed_duplicate(self):
        self.assertTrue(
            validate([ConductorIdentity("amd-6", enrolled=False, dispatched=False)])
        )
        self.assertTrue(
            validate([ConductorIdentity("amd-6"), ConductorIdentity("amd-6")])
        )


if __name__ == "__main__":
    unittest.main()
