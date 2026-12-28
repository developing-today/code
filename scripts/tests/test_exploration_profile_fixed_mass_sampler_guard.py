import sys, unittest

sys.path.insert(0, "scripts")
import exploration_profile_fixed_mass_sampler_guard as g


class T(unittest.TestCase):
    def good(self):
        return {k: True for k, _ in g.RULES}

    def test_0_profile_versioned(self):
        r = self.good()
        r["profile_versioned"] = False
        self.assertTrue(any(e.startswith("profile_versioned") for e in g.validate(r)))

    def test_1_feature_disabled_default(self):
        r = self.good()
        r["feature_disabled_default"] = False
        self.assertTrue(
            any(e.startswith("feature_disabled_default") for e in g.validate(r))
        )

    def test_2_fixed_mass_total(self):
        r = self.good()
        r["fixed_mass_total"] = False
        self.assertTrue(any(e.startswith("fixed_mass_total") for e in g.validate(r)))

    def test_3_sampler_stable_seeded(self):
        r = self.good()
        r["sampler_stable_seeded"] = False
        self.assertTrue(
            any(e.startswith("sampler_stable_seeded") for e in g.validate(r))
        )

    def test_4_candidate_set_recorded(self):
        r = self.good()
        r["candidate_set_recorded"] = False
        self.assertTrue(
            any(e.startswith("candidate_set_recorded") for e in g.validate(r))
        )

    def test_5_no_starvation_floor(self):
        r = self.good()
        r["no_starvation_floor"] = False
        self.assertTrue(any(e.startswith("no_starvation_floor") for e in g.validate(r)))

    def test_6_profile_change_audited(self):
        r = self.good()
        r["profile_change_audited"] = False
        self.assertTrue(
            any(e.startswith("profile_change_audited") for e in g.validate(r))
        )

    def test_7_draw_receipt_recorded(self):
        r = self.good()
        r["draw_receipt_recorded"] = False
        self.assertTrue(
            any(e.startswith("draw_receipt_recorded") for e in g.validate(r))
        )

    def test_good_record_passes(self):
        self.assertEqual(g.validate(self.good()), [])

    def test_self_check(self):
        self.assertTrue(g.self_check())


if __name__ == "__main__":
    unittest.main()
