import sys, unittest

sys.path.insert(0, "scripts")
from midway_settlement_ledger_guard import MidwaySettlementLedgerSlice, validate, _sound


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_single_ledger(self):
        kw = dict(
            name="g",
            single_ledger=True,
            conservation_proven=True,
            replay_clock_tested=True,
            priority_ties_deterministic=True,
            isolated_room_unreachable=True,
            catalogue_row=True,
            web_adapter=True,
            stdio_adapter=True,
        )
        kw["single_ledger"] = False
        self.assertEqual(len(validate([MidwaySettlementLedgerSlice(**kw)])), 1)

    def test_conservation_proven(self):
        kw = dict(
            name="g",
            single_ledger=True,
            conservation_proven=True,
            replay_clock_tested=True,
            priority_ties_deterministic=True,
            isolated_room_unreachable=True,
            catalogue_row=True,
            web_adapter=True,
            stdio_adapter=True,
        )
        kw["conservation_proven"] = False
        self.assertEqual(len(validate([MidwaySettlementLedgerSlice(**kw)])), 1)

    def test_replay_clock_tested(self):
        kw = dict(
            name="g",
            single_ledger=True,
            conservation_proven=True,
            replay_clock_tested=True,
            priority_ties_deterministic=True,
            isolated_room_unreachable=True,
            catalogue_row=True,
            web_adapter=True,
            stdio_adapter=True,
        )
        kw["replay_clock_tested"] = False
        self.assertEqual(len(validate([MidwaySettlementLedgerSlice(**kw)])), 1)

    def test_priority_ties_deterministic(self):
        kw = dict(
            name="g",
            single_ledger=True,
            conservation_proven=True,
            replay_clock_tested=True,
            priority_ties_deterministic=True,
            isolated_room_unreachable=True,
            catalogue_row=True,
            web_adapter=True,
            stdio_adapter=True,
        )
        kw["priority_ties_deterministic"] = False
        self.assertEqual(len(validate([MidwaySettlementLedgerSlice(**kw)])), 1)

    def test_isolated_room_unreachable(self):
        kw = dict(
            name="g",
            single_ledger=True,
            conservation_proven=True,
            replay_clock_tested=True,
            priority_ties_deterministic=True,
            isolated_room_unreachable=True,
            catalogue_row=True,
            web_adapter=True,
            stdio_adapter=True,
        )
        kw["isolated_room_unreachable"] = False
        self.assertEqual(len(validate([MidwaySettlementLedgerSlice(**kw)])), 1)

    def test_catalogue_row(self):
        kw = dict(
            name="g",
            single_ledger=True,
            conservation_proven=True,
            replay_clock_tested=True,
            priority_ties_deterministic=True,
            isolated_room_unreachable=True,
            catalogue_row=True,
            web_adapter=True,
            stdio_adapter=True,
        )
        kw["catalogue_row"] = False
        self.assertEqual(len(validate([MidwaySettlementLedgerSlice(**kw)])), 1)

    def test_web_adapter(self):
        kw = dict(
            name="g",
            single_ledger=True,
            conservation_proven=True,
            replay_clock_tested=True,
            priority_ties_deterministic=True,
            isolated_room_unreachable=True,
            catalogue_row=True,
            web_adapter=True,
            stdio_adapter=True,
        )
        kw["web_adapter"] = False
        self.assertEqual(len(validate([MidwaySettlementLedgerSlice(**kw)])), 1)


if __name__ == "__main__":
    unittest.main()
