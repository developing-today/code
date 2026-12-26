import sys, unittest

sys.path.insert(0, "scripts")
from spaces_plan_parity_guard import SpacesPlanParityGuardSlice, validate, _sound


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_missing_selectable_baselines(self):
        self.assertTrue(
            any(
                "multiple selectable baselines pr" in x
                for x in validate(
                    [
                        SpacesPlanParityGuardSlice(
                            "x",
                            selectable_baselines=False,
                            derived_columns=True,
                            sortable_columns=True,
                            dominance_filters=True,
                            provider_selection=True,
                            carbon_parity=True,
                            one_data_load=True,
                            parity_acceptance=True,
                        )
                    ]
                )
            )
        )

    def test_missing_derived_columns(self):
        self.assertTrue(
            any(
                "score-vs-cost and score-vs-speed" in x
                for x in validate(
                    [
                        SpacesPlanParityGuardSlice(
                            "x",
                            selectable_baselines=True,
                            derived_columns=False,
                            sortable_columns=True,
                            dominance_filters=True,
                            provider_selection=True,
                            carbon_parity=True,
                            one_data_load=True,
                            parity_acceptance=True,
                        )
                    ]
                )
            )
        )

    def test_missing_sortable_columns(self):
        self.assertTrue(
            any(
                "every table column sortable" in x
                for x in validate(
                    [
                        SpacesPlanParityGuardSlice(
                            "x",
                            selectable_baselines=True,
                            derived_columns=True,
                            sortable_columns=False,
                            dominance_filters=True,
                            provider_selection=True,
                            carbon_parity=True,
                            one_data_load=True,
                            parity_acceptance=True,
                        )
                    ]
                )
            )
        )

    def test_missing_dominance_filters(self):
        self.assertTrue(
            any(
                "hide slower/dumber/more-expensiv" in x
                for x in validate(
                    [
                        SpacesPlanParityGuardSlice(
                            "x",
                            selectable_baselines=True,
                            derived_columns=True,
                            sortable_columns=True,
                            dominance_filters=False,
                            provider_selection=True,
                            carbon_parity=True,
                            one_data_load=True,
                            parity_acceptance=True,
                        )
                    ]
                )
            )
        )

    def test_missing_provider_selection(self):
        self.assertTrue(
            any(
                "provider-level selection/filteri" in x
                for x in validate(
                    [
                        SpacesPlanParityGuardSlice(
                            "x",
                            selectable_baselines=True,
                            derived_columns=True,
                            sortable_columns=True,
                            dominance_filters=True,
                            provider_selection=False,
                            carbon_parity=True,
                            one_data_load=True,
                            parity_acceptance=True,
                        )
                    ]
                )
            )
        )

    def test_missing_carbon_parity(self):
        self.assertTrue(
            any(
                "Carbon present with measured/gue" in x
                for x in validate(
                    [
                        SpacesPlanParityGuardSlice(
                            "x",
                            selectable_baselines=True,
                            derived_columns=True,
                            sortable_columns=True,
                            dominance_filters=True,
                            provider_selection=True,
                            carbon_parity=False,
                            one_data_load=True,
                            parity_acceptance=True,
                        )
                    ]
                )
            )
        )

    def test_duplicate(self):
        self.assertTrue(validate([_sound(), _sound()]))


if __name__ == "__main__":
    unittest.main()
