import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from otel_k8sevents_receiver import parse_duration, validate_deployment


def clean_config():
    return {
        "replicas": 2, "leader_election": True,
        "strategy": {"type": "RollingUpdate"},
        "checkpoint": {"storage": True, "access_modes": ["ReadWriteMany"]},
        "receiver": {"dedup_interval": "10m"},
        "rbac": {"resources": ["events"], "verbs": ["get", "list", "watch"]},
    }


class K8sEventsReceiverTest(unittest.TestCase):
    def test_leader_elected_pair_passes(self):
        errors, warnings = validate_deployment(clean_config())
        self.assertEqual([], errors)
        self.assertEqual([], warnings)

    def test_multiple_replicas_need_leader_election(self):
        cfg = clean_config()
        cfg["leader_election"] = False
        errors, _ = validate_deployment(cfg)
        self.assertTrue(any("leader election" in e for e in errors))

    def test_single_replica_must_not_surge(self):
        cfg = clean_config()
        cfg.update(replicas=1, leader_election=False)
        errors, _ = validate_deployment(cfg)
        self.assertTrue(any("two receivers" in e for e in errors))
        cfg["strategy"] = {"type": "Recreate"}
        errors, _ = validate_deployment(cfg)
        self.assertEqual([], errors)

    def test_checkpoint_needs_readwritemany_for_failover(self):
        cfg = clean_config()
        cfg["checkpoint"] = {"storage": True,
                             "access_modes": ["ReadWriteOnce"]}
        errors, _ = validate_deployment(cfg)
        self.assertTrue(any("ReadWriteMany" in e for e in errors))
        cfg["checkpoint"] = {"storage": False}
        errors, warnings = validate_deployment(cfg)
        self.assertEqual([], errors)
        self.assertTrue(warnings)

    def test_dedup_interval_bounded(self):
        self.assertEqual(600, parse_duration("10m"))
        for bad in ("30s", "48h", "soon"):
            cfg = clean_config()
            cfg["receiver"] = {"dedup_interval": bad}
            errors, _ = validate_deployment(cfg)
            self.assertTrue(errors, bad)

    def test_rbac_watch_events(self):
        cfg = clean_config()
        cfg["rbac"] = {"resources": ["events"], "verbs": ["get", "list"]}
        errors, _ = validate_deployment(cfg)
        self.assertTrue(any("watch" in e for e in errors))


if __name__ == "__main__":
    unittest.main()
