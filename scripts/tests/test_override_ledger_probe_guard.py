import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from override_ledger_probe_guard import validate_probe_outcome

E = {
    "changed": "unit foo",
    "host": "amd-6",
    "reason": "hotfix",
    "issue": "#18342",
    "probe_declared": True,
    "probe_age_seconds": 60,
    "probe_passed": True,
    "flake_expresses_fix": True,
    "closed": True,
    "unrectified_cycles": 0,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate_probe_outcome(E), [])

    def test_missing_reason_refused(self):
        self.assertTrue(validate_probe_outcome(dict(E, reason="")))

    def test_no_probe_refused(self):
        self.assertTrue(validate_probe_outcome(dict(E, probe_declared=False)))

    def test_stale_probe_close_refused(self):
        self.assertTrue(validate_probe_outcome(dict(E, probe_age_seconds=2 * 86_400)))

    def test_close_without_pass_refused(self):
        self.assertTrue(validate_probe_outcome(dict(E, probe_passed=False)))

    def test_close_before_flake_refused(self):
        self.assertTrue(validate_probe_outcome(dict(E, flake_expresses_fix=False)))

    def test_switch_despite_divergence_refused(self):
        self.assertTrue(
            validate_probe_outcome(dict(E, switch_proceeded_despite_divergence=True))
        )

    def test_three_cycles_escalates(self):
        self.assertTrue(
            validate_probe_outcome(dict(E, closed=False, unrectified_cycles=3))
        )


if __name__ == "__main__":
    unittest.main()
