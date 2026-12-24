import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import nixos_autorebuild_health_gate as m


class T(unittest.TestCase):
    def good(self):
        return {
            "disk_free_gb": 100,
            "previous_generation_retained": True,
            "build_succeeded": True,
        }

    def test_good(self):
        self.assertEqual(m.check_activation(self.good()), [])

    def test_disk_low(self):
        s = self.good()
        s["disk_free_gb"] = 5
        self.assertTrue(any("floor" in f for f in m.check_activation(s)))

    def test_disk_unmeasured(self):
        s = self.good()
        del s["disk_free_gb"]
        self.assertTrue(m.check_activation(s))

    def test_session(self):
        s = self.good()
        s["active_user_session"] = True
        self.assertTrue(any("defer" in f for f in m.check_activation(s)))

    def test_no_rollback_gen(self):
        s = self.good()
        s["previous_generation_retained"] = False
        self.assertTrue(m.check_activation(s))

    def test_build_failed(self):
        s = self.good()
        s["build_succeeded"] = False
        self.assertTrue(m.check_activation(s))

    def test_forced(self):
        s = self.good()
        s["gate_failed"] = s["activated_anyway"] = True
        self.assertTrue(any("never force" in f for f in m.check_activation(s)))

    def test_deferral_escalation(self):
        s = self.good()
        s["consecutive_deferrals"] = 3
        self.assertTrue(any("escalate" in f for f in m.check_activation(s)))


if __name__ == "__main__":
    unittest.main()
