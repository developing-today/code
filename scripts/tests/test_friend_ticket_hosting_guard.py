import sys, unittest

sys.path.insert(0, "scripts")
from friend_ticket_hosting_guard import FriendTicketHostingGuardSlice, validate, _sound


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_missing_ticket_invite(self):
        self.assertTrue(
            any(
                "id://ticket invite required" in x
                for x in validate(
                    [
                        FriendTicketHostingGuardSlice(
                            "x",
                            ticket_invite=False,
                            qr_join=True,
                            relay_fallback=True,
                            preflight_diff=True,
                            offline_ux_honest=True,
                            turns_queued=True,
                            handover_optional=True,
                            ticket_expiry=True,
                        )
                    ]
                )
            )
        )

    def test_missing_qr_join(self):
        self.assertTrue(
            any(
                "QR join path required" in x
                for x in validate(
                    [
                        FriendTicketHostingGuardSlice(
                            "x",
                            ticket_invite=True,
                            qr_join=False,
                            relay_fallback=True,
                            preflight_diff=True,
                            offline_ux_honest=True,
                            turns_queued=True,
                            handover_optional=True,
                            ticket_expiry=True,
                        )
                    ]
                )
            )
        )

    def test_missing_relay_fallback(self):
        self.assertTrue(
            any(
                "dumb-relay fallback required" in x
                for x in validate(
                    [
                        FriendTicketHostingGuardSlice(
                            "x",
                            ticket_invite=True,
                            qr_join=True,
                            relay_fallback=False,
                            preflight_diff=True,
                            offline_ux_honest=True,
                            turns_queued=True,
                            handover_optional=True,
                            ticket_expiry=True,
                        )
                    ]
                )
            )
        )

    def test_missing_preflight_diff(self):
        self.assertTrue(
            any(
                "pre-flight capability/performa" in x
                for x in validate(
                    [
                        FriendTicketHostingGuardSlice(
                            "x",
                            ticket_invite=True,
                            qr_join=True,
                            relay_fallback=True,
                            preflight_diff=False,
                            offline_ux_honest=True,
                            turns_queued=True,
                            handover_optional=True,
                            ticket_expiry=True,
                        )
                    ]
                )
            )
        )

    def test_missing_offline_ux_honest(self):
        self.assertTrue(
            any(
                "offline-host status must be ho" in x
                for x in validate(
                    [
                        FriendTicketHostingGuardSlice(
                            "x",
                            ticket_invite=True,
                            qr_join=True,
                            relay_fallback=True,
                            preflight_diff=True,
                            offline_ux_honest=False,
                            turns_queued=True,
                            handover_optional=True,
                            ticket_expiry=True,
                        )
                    ]
                )
            )
        )

    def test_missing_turns_queued(self):
        self.assertTrue(
            any(
                "locally queued turns while hos" in x
                for x in validate(
                    [
                        FriendTicketHostingGuardSlice(
                            "x",
                            ticket_invite=True,
                            qr_join=True,
                            relay_fallback=True,
                            preflight_diff=True,
                            offline_ux_honest=True,
                            turns_queued=False,
                            handover_optional=True,
                            ticket_expiry=True,
                        )
                    ]
                )
            )
        )

    def test_duplicate(self):
        self.assertTrue(validate([_sound(), _sound()]))


if __name__ == "__main__":
    unittest.main()
