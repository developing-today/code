import sys, unittest

sys.path.insert(0, "scripts")
from midway_coop_projection_guard import MidwayCoopProjectionSlice, validate, _sound


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_private_omitted_from_shared(self):
        kw = dict(
            name="g",
            private_omitted_from_shared=True,
            pass_and_play=True,
            seat_change_rejoin_tested=True,
            simultaneous_claim_single_outcome=True,
            secret_reveal_atomic=True,
            disconnect_isolation=True,
            catalogue_row=True,
            web_adapter=True,
        )
        kw["private_omitted_from_shared"] = False
        self.assertEqual(len(validate([MidwayCoopProjectionSlice(**kw)])), 1)

    def test_pass_and_play(self):
        kw = dict(
            name="g",
            private_omitted_from_shared=True,
            pass_and_play=True,
            seat_change_rejoin_tested=True,
            simultaneous_claim_single_outcome=True,
            secret_reveal_atomic=True,
            disconnect_isolation=True,
            catalogue_row=True,
            web_adapter=True,
        )
        kw["pass_and_play"] = False
        self.assertEqual(len(validate([MidwayCoopProjectionSlice(**kw)])), 1)

    def test_seat_change_rejoin_tested(self):
        kw = dict(
            name="g",
            private_omitted_from_shared=True,
            pass_and_play=True,
            seat_change_rejoin_tested=True,
            simultaneous_claim_single_outcome=True,
            secret_reveal_atomic=True,
            disconnect_isolation=True,
            catalogue_row=True,
            web_adapter=True,
        )
        kw["seat_change_rejoin_tested"] = False
        self.assertEqual(len(validate([MidwayCoopProjectionSlice(**kw)])), 1)

    def test_simultaneous_claim_single_outcome(self):
        kw = dict(
            name="g",
            private_omitted_from_shared=True,
            pass_and_play=True,
            seat_change_rejoin_tested=True,
            simultaneous_claim_single_outcome=True,
            secret_reveal_atomic=True,
            disconnect_isolation=True,
            catalogue_row=True,
            web_adapter=True,
        )
        kw["simultaneous_claim_single_outcome"] = False
        self.assertEqual(len(validate([MidwayCoopProjectionSlice(**kw)])), 1)

    def test_secret_reveal_atomic(self):
        kw = dict(
            name="g",
            private_omitted_from_shared=True,
            pass_and_play=True,
            seat_change_rejoin_tested=True,
            simultaneous_claim_single_outcome=True,
            secret_reveal_atomic=True,
            disconnect_isolation=True,
            catalogue_row=True,
            web_adapter=True,
        )
        kw["secret_reveal_atomic"] = False
        self.assertEqual(len(validate([MidwayCoopProjectionSlice(**kw)])), 1)

    def test_disconnect_isolation(self):
        kw = dict(
            name="g",
            private_omitted_from_shared=True,
            pass_and_play=True,
            seat_change_rejoin_tested=True,
            simultaneous_claim_single_outcome=True,
            secret_reveal_atomic=True,
            disconnect_isolation=True,
            catalogue_row=True,
            web_adapter=True,
        )
        kw["disconnect_isolation"] = False
        self.assertEqual(len(validate([MidwayCoopProjectionSlice(**kw)])), 1)

    def test_catalogue_row(self):
        kw = dict(
            name="g",
            private_omitted_from_shared=True,
            pass_and_play=True,
            seat_change_rejoin_tested=True,
            simultaneous_claim_single_outcome=True,
            secret_reveal_atomic=True,
            disconnect_isolation=True,
            catalogue_row=True,
            web_adapter=True,
        )
        kw["catalogue_row"] = False
        self.assertEqual(len(validate([MidwayCoopProjectionSlice(**kw)])), 1)


if __name__ == "__main__":
    unittest.main()
