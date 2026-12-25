import sys, unittest

sys.path.insert(0, "scripts")
from iroh_pilot_measure_guard import IrohPilotMeasureGuardSlice, validate, _sound


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_missing_one_seat_class(self):
        self.assertTrue(
            any(
                "pilot limited to one non-Muse se" in x
                for x in validate(
                    [
                        IrohPilotMeasureGuardSlice(
                            "x",
                            one_seat_class=False,
                            one_host=True,
                            nodeid_in_registry=True,
                            version_pinned=True,
                            four_measures=True,
                            baseline_named=True,
                            relay_recorded=True,
                            verdict_on_numbers=True,
                        )
                    ]
                )
            )
        )

    def test_missing_one_host(self):
        self.assertTrue(
            any(
                "pilot limited to one named host" in x
                for x in validate(
                    [
                        IrohPilotMeasureGuardSlice(
                            "x",
                            one_seat_class=True,
                            one_host=False,
                            nodeid_in_registry=True,
                            version_pinned=True,
                            four_measures=True,
                            baseline_named=True,
                            relay_recorded=True,
                            verdict_on_numbers=True,
                        )
                    ]
                )
            )
        )

    def test_missing_nodeid_in_registry(self):
        self.assertTrue(
            any(
                "NodeId recorded as registry offe" in x
                for x in validate(
                    [
                        IrohPilotMeasureGuardSlice(
                            "x",
                            one_seat_class=True,
                            one_host=True,
                            nodeid_in_registry=False,
                            version_pinned=True,
                            four_measures=True,
                            baseline_named=True,
                            relay_recorded=True,
                            verdict_on_numbers=True,
                        )
                    ]
                )
            )
        )

    def test_missing_version_pinned(self):
        self.assertTrue(
            any(
                "iroh version pinned behind fleet" in x
                for x in validate(
                    [
                        IrohPilotMeasureGuardSlice(
                            "x",
                            one_seat_class=True,
                            one_host=True,
                            nodeid_in_registry=True,
                            version_pinned=False,
                            four_measures=True,
                            baseline_named=True,
                            relay_recorded=True,
                            verdict_on_numbers=True,
                        )
                    ]
                )
            )
        )

    def test_missing_four_measures(self):
        self.assertTrue(
            any(
                "direct-path rate, setup p50/p99," in x
                for x in validate(
                    [
                        IrohPilotMeasureGuardSlice(
                            "x",
                            one_seat_class=True,
                            one_host=True,
                            nodeid_in_registry=True,
                            version_pinned=True,
                            four_measures=False,
                            baseline_named=True,
                            relay_recorded=True,
                            verdict_on_numbers=True,
                        )
                    ]
                )
            )
        )

    def test_missing_baseline_named(self):
        self.assertTrue(
            any(
                "measures compared against the na" in x
                for x in validate(
                    [
                        IrohPilotMeasureGuardSlice(
                            "x",
                            one_seat_class=True,
                            one_host=True,
                            nodeid_in_registry=True,
                            version_pinned=True,
                            four_measures=True,
                            baseline_named=False,
                            relay_recorded=True,
                            verdict_on_numbers=True,
                        )
                    ]
                )
            )
        )

    def test_duplicate(self):
        self.assertTrue(validate([_sound(), _sound()]))


if __name__ == "__main__":
    unittest.main()
