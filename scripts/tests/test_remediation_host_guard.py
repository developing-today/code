import sys, unittest

sys.path.insert(0, "scripts")
from remediation_host_guard import *

DECIDE = lambda f, s, c: "restart-collector" if f.get("bad") else None
GOOD = {
    "persists_state_durably": True,
    "loads_state_on_tick": True,
    "injected_runner": True,
    "adds_second_gate": False,
    "escalation_reads_empty_state": False,
    "live_enablement_in_issue": False,
}


class T(unittest.TestCase):
    def test_bad_feed_runs_once(self):
        ex, st, fi = host_tick(
            [{"name": "feed", "bad": True}],
            {"attempts": []},
            {"restart-collector"},
            DECIDE,
        )
        self.assertEqual(len(ex), 1)
        self.assertEqual(len(st["attempts"]), 1)

    def test_stateful_refused(self):
        ex, st, fi = host_tick(
            [{"name": "database", "bad": True}],
            {"attempts": []},
            {"restart-collector"},
            DECIDE,
        )
        self.assertEqual(ex, [])
        self.assertTrue(fi)

    def test_catalogue_only(self):
        ex, st, fi = host_tick(
            [{"name": "feed", "bad": True}], {"attempts": []}, set(), DECIDE
        )
        self.assertEqual(ex, [])

    def test_healthy_no_action(self):
        ex, st, fi = host_tick(
            [{"name": "feed"}], {"attempts": []}, {"restart-collector"}, DECIDE
        )
        self.assertEqual(ex, [])

    def test_good_host(self):
        self.assertEqual(validate_host(GOOD), [])

    def test_second_gate_refused(self):
        self.assertTrue(validate_host(dict(GOOD, adds_second_gate=True)))

    def test_empty_state_refused(self):
        self.assertTrue(validate_host(dict(GOOD, escalation_reads_empty_state=True)))

    def test_escalation_phase(self):
        self.assertEqual(escalation_phase({"phase": "attempted"}), "attempted")
        self.assertEqual(escalation_phase(None), "detected")


if __name__ == "__main__":
    unittest.main()
