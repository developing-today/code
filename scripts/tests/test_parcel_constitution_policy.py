import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from parcel_constitution_policy import (
    ConstitutionError,
    amend,
    delegate,
    emergency_action,
    moderate,
)

PARCEL = {"id": "p1", "owner": "ada"}


class T(unittest.TestCase):
    def test_delegation_attenuates(self):
        g = delegate(PARCEL, {"write", "invite"}, "bo", {"write"}, 1)
        self.assertEqual(g["rights"], ["write"])
        self.assertFalse(g["tokenized"])

    def test_delegation_cannot_amplify(self):
        with self.assertRaises(ConstitutionError):
            delegate(PARCEL, {"write"}, "bo", {"write", "sell"}, 1)

    def test_delegation_depth_bounded(self):
        with self.assertRaises(ConstitutionError):
            delegate(PARCEL, {"write"}, "bo", {"write"}, 99)

    def test_emergency_expires_and_is_operator_only(self):
        a = emergency_action("pause_world", "host_operator", 0, 3600)
        self.assertFalse(a["becomes_permanent"])
        with self.assertRaises(ConstitutionError):
            emergency_action("pause_world", "member", 0, 3600)
        with self.assertRaises(ConstitutionError):
            emergency_action("pause_world", "host_operator", 0, 10**9)

    def test_operator_cannot_moderate(self):
        with self.assertRaises(ConstitutionError):
            emergency_action("remove_content", "host_operator", 0, 60)
        with self.assertRaises(ConstitutionError):
            moderate("remove_content", "host_operator", PARCEL, 3600)

    def test_moderation_appealable_preapproval_opt_in(self):
        m = moderate("mute_member", "moderator", PARCEL, 3600)
        self.assertFalse(m["pre_approval"])
        opted = {**PARCEL, "pre_approval_opt_in": True}
        self.assertTrue(
            moderate("mute_member", "moderator", opted, 3600)["pre_approval"]
        )
        with self.assertRaises(ConstitutionError):
            moderate("mute_member", "moderator", PARCEL, 0)

    def test_amendment_supermajority_and_delay(self):
        with self.assertRaises(ConstitutionError):
            amend({"id": "c1"}, 1, 3, 0, 10**9)
        pending = amend({"id": "c1"}, 2, 3, 0, 10)
        self.assertEqual(pending["governing"], "c1")
        done = amend({"id": "c1"}, 2, 3, 0, 10**9)
        self.assertTrue(done["adopted"])


if __name__ == "__main__":
    unittest.main()
