import sys, unittest

sys.path.insert(0, "scripts")
from grant_cost_audience_guard import GrantCostAudienceGuardSlice, validate, _sound


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_missing_cost_carried(self):
        self.assertTrue(
            any(
                "grant must carry admission cos" in x
                for x in validate(
                    [
                        GrantCostAudienceGuardSlice(
                            "x",
                            cost_carried=False,
                            audience_carried=True,
                            attenuation_defined=True,
                            bucket_transition_defined=True,
                            admission_enforces=True,
                            refusals_journaled=True,
                            default_rate_fixed=True,
                            nondefault_needs_terms=True,
                        )
                    ]
                )
            )
        )

    def test_missing_audience_carried(self):
        self.assertTrue(
            any(
                "grant must carry audience" in x
                for x in validate(
                    [
                        GrantCostAudienceGuardSlice(
                            "x",
                            cost_carried=True,
                            audience_carried=False,
                            attenuation_defined=True,
                            bucket_transition_defined=True,
                            admission_enforces=True,
                            refusals_journaled=True,
                            default_rate_fixed=True,
                            nondefault_needs_terms=True,
                        )
                    ]
                )
            )
        )

    def test_missing_attenuation_defined(self):
        self.assertTrue(
            any(
                "authority/attenuation semantic" in x
                for x in validate(
                    [
                        GrantCostAudienceGuardSlice(
                            "x",
                            cost_carried=True,
                            audience_carried=True,
                            attenuation_defined=False,
                            bucket_transition_defined=True,
                            admission_enforces=True,
                            refusals_journaled=True,
                            default_rate_fixed=True,
                            nondefault_needs_terms=True,
                        )
                    ]
                )
            )
        )

    def test_missing_bucket_transition_defined(self):
        self.assertTrue(
            any(
                "rate-bucket transition semanti" in x
                for x in validate(
                    [
                        GrantCostAudienceGuardSlice(
                            "x",
                            cost_carried=True,
                            audience_carried=True,
                            attenuation_defined=True,
                            bucket_transition_defined=False,
                            admission_enforces=True,
                            refusals_journaled=True,
                            default_rate_fixed=True,
                            nondefault_needs_terms=True,
                        )
                    ]
                )
            )
        )

    def test_missing_admission_enforces(self):
        self.assertTrue(
            any(
                "admission must enforce grant t" in x
                for x in validate(
                    [
                        GrantCostAudienceGuardSlice(
                            "x",
                            cost_carried=True,
                            audience_carried=True,
                            attenuation_defined=True,
                            bucket_transition_defined=True,
                            admission_enforces=False,
                            refusals_journaled=True,
                            default_rate_fixed=True,
                            nondefault_needs_terms=True,
                        )
                    ]
                )
            )
        )

    def test_missing_refusals_journaled(self):
        self.assertTrue(
            any(
                "rate refusals must be journale" in x
                for x in validate(
                    [
                        GrantCostAudienceGuardSlice(
                            "x",
                            cost_carried=True,
                            audience_carried=True,
                            attenuation_defined=True,
                            bucket_transition_defined=True,
                            admission_enforces=True,
                            refusals_journaled=False,
                            default_rate_fixed=True,
                            nondefault_needs_terms=True,
                        )
                    ]
                )
            )
        )

    def test_duplicate(self):
        self.assertTrue(validate([_sound(), _sound()]))


if __name__ == "__main__":
    unittest.main()
