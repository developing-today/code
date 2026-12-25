import sys, unittest

sys.path.insert(0, "scripts")
import desired_observed_reconcile_freshness_guard as g


class T(unittest.TestCase):
    def good(self):
        return {k: True for k, _ in g.RULES}

    def test_0_desired_observed_separate(self):
        r = self.good()
        r["desired_observed_separate"] = False
        self.assertTrue(
            any(e.startswith("desired_observed_separate") for e in g.validate(r))
        )

    def test_1_readback_receipt_required(self):
        r = self.good()
        r["readback_receipt_required"] = False
        self.assertTrue(
            any(e.startswith("readback_receipt_required") for e in g.validate(r))
        )

    def test_2_drift_named_not_silenced(self):
        r = self.good()
        r["drift_named_not_silenced"] = False
        self.assertTrue(
            any(e.startswith("drift_named_not_silenced") for e in g.validate(r))
        )

    def test_3_stale_read_not_fresh(self):
        r = self.good()
        r["stale_read_not_fresh"] = False
        self.assertTrue(
            any(e.startswith("stale_read_not_fresh") for e in g.validate(r))
        )

    def test_4_rollback_control_named(self):
        r = self.good()
        r["rollback_control_named"] = False
        self.assertTrue(
            any(e.startswith("rollback_control_named") for e in g.validate(r))
        )

    def test_5_conflict_state_distinct(self):
        r = self.good()
        r["conflict_state_distinct"] = False
        self.assertTrue(
            any(e.startswith("conflict_state_distinct") for e in g.validate(r))
        )

    def test_6_verified_complete_evidence(self):
        r = self.good()
        r["verified_complete_evidence"] = False
        self.assertTrue(
            any(e.startswith("verified_complete_evidence") for e in g.validate(r))
        )

    def test_7_pending_sync_visible(self):
        r = self.good()
        r["pending_sync_visible"] = False
        self.assertTrue(
            any(e.startswith("pending_sync_visible") for e in g.validate(r))
        )

    def test_good_record_passes(self):
        self.assertEqual(g.validate(self.good()), [])

    def test_self_check(self):
        self.assertTrue(g.self_check())


if __name__ == "__main__":
    unittest.main()
