import sys, unittest

sys.path.insert(0, "scripts")
import operational_recovery_runbook_telemetry_guard as g


class T(unittest.TestCase):
    def good(self):
        return {k: True for k, _ in g.RULES}

    def test_0_unknown_state_inspectable(self):
        r = self.good()
        r["unknown_state_inspectable"] = False
        self.assertTrue(
            any(e.startswith("unknown_state_inspectable") for e in g.validate(r))
        )

    def test_1_safe_reconcile_procedure(self):
        r = self.good()
        r["safe_reconcile_procedure"] = False
        self.assertTrue(
            any(e.startswith("safe_reconcile_procedure") for e in g.validate(r))
        )

    def test_2_reauthorize_explicit(self):
        r = self.good()
        r["reauthorize_explicit"] = False
        self.assertTrue(
            any(e.startswith("reauthorize_explicit") for e in g.validate(r))
        )

    def test_3_telemetry_emitted(self):
        r = self.good()
        r["telemetry_emitted"] = False
        self.assertTrue(any(e.startswith("telemetry_emitted") for e in g.validate(r)))

    def test_4_runbook_linked(self):
        r = self.good()
        r["runbook_linked"] = False
        self.assertTrue(any(e.startswith("runbook_linked") for e in g.validate(r)))

    def test_5_stuck_age_bound(self):
        r = self.good()
        r["stuck_age_bound"] = False
        self.assertTrue(any(e.startswith("stuck_age_bound") for e in g.validate(r)))

    def test_6_no_silent_discard(self):
        r = self.good()
        r["no_silent_discard"] = False
        self.assertTrue(any(e.startswith("no_silent_discard") for e in g.validate(r)))

    def test_7_checkpoint_expiry_recovery(self):
        r = self.good()
        r["checkpoint_expiry_recovery"] = False
        self.assertTrue(
            any(e.startswith("checkpoint_expiry_recovery") for e in g.validate(r))
        )

    def test_good_record_passes(self):
        self.assertEqual(g.validate(self.good()), [])

    def test_self_check(self):
        self.assertTrue(g.self_check())


if __name__ == "__main__":
    unittest.main()
