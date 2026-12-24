import importlib.util, sys, unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "writer_lease_policy.py"
spec = importlib.util.spec_from_file_location("writer_lease_policy", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class T(unittest.TestCase):
    def lease(self):
        return mod.Lease("sat-1", "laptop", 1, 1000)

    def test_record_writer_may_mutate(self):
        self.assertTrue(mod.may_mutate(self.lease(), "laptop", 1))

    def test_non_record_aborts(self):
        self.assertFalse(mod.may_mutate(self.lease(), "hosted", 1))

    def test_flip_stops_running_writer(self):
        f = mod.flip(self.lease(), "hosted", 1100)
        self.assertEqual(f.epoch, 2)
        self.assertFalse(mod.may_mutate(f, "laptop", 1))
        self.assertTrue(mod.may_mutate(f, "hosted", 2))

    def test_flip_same_writer_refused(self):
        with self.assertRaises(ValueError):
            mod.flip(self.lease(), "laptop", 1100)

    def test_heartbeat_rules(self):
        self.assertEqual(
            mod.heartbeat(self.lease(), "laptop", 1, 1200).heartbeat_at, 1200
        )
        with self.assertRaises(PermissionError):
            mod.heartbeat(self.lease(), "hosted", 1, 1200)
        with self.assertRaises(ValueError):
            mod.heartbeat(self.lease(), "laptop", 1, 900)

    def test_takeover_only_when_stale(self):
        self.assertFalse(mod.takeover_allowed(self.lease(), 1100))
        self.assertTrue(mod.takeover_allowed(self.lease(), 2000))

    def test_laptop_mode(self):
        self.assertEqual(mod.laptop_mode(self.lease()), "writer")
        self.assertEqual(
            mod.laptop_mode(mod.flip(self.lease(), "hosted", 1100)),
            "read-only-verifier",
        )

    def test_provenance(self):
        self.assertIsNone(mod.provenance_finding(self.lease(), "laptop", 1))
        self.assertIn("non-record", mod.provenance_finding(self.lease(), "hosted", 1))
        self.assertIn("stale epoch", mod.provenance_finding(self.lease(), "laptop", 0))


if __name__ == "__main__":
    unittest.main()
