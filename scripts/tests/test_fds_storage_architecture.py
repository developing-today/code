import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fds_storage_architecture import (
    validate_architecture, validate_fencing_event,
)


def clean_config():
    nodes = [{"name": f"data{i}", "nic_gbps": 25, "disk_gbps": 20}
             for i in range(4)]
    nodes.append({"name": "meta0", "nic_gbps": 25, "disk_gbps": 20,
                  "metadata": True})
    return {
        "nodes": nodes, "replication": 3,
        "placement": {"t1": ["data0", "data1", "data2"],
                      "t2": ["data1", "data2", "data3"]},
        "fencing": {n["name"]: 1 for n in nodes},
        "fenced": [],
    }


class FdsStorageArchitectureTest(unittest.TestCase):
    def test_clean_architecture_passes(self):
        errors, warnings = validate_architecture(clean_config())
        self.assertEqual([], errors)
        self.assertEqual([], warnings)

    def test_metadata_node_in_data_path_rejected(self):
        cfg = clean_config()
        cfg["placement"]["t1"] = ["data0", "data1", "meta0"]
        errors, _ = validate_architecture(cfg)
        self.assertTrue(any("off the data path" in e for e in errors))

    def test_replication_and_duplicates(self):
        cfg = clean_config()
        cfg["placement"]["t1"] = ["data0", "data1"]
        cfg["placement"]["t2"] = ["data1", "data1", "data3"]
        errors, _ = validate_architecture(cfg)
        self.assertTrue(any("replicas" in e for e in errors))
        self.assertTrue(any("duplicate" in e for e in errors))

    def test_nic_disk_balance(self):
        cfg = clean_config()
        cfg["nodes"][0]["nic_gbps"] = 10
        cfg["nodes"][1]["nic_gbps"] = 100
        errors, warnings = validate_architecture(cfg)
        self.assertTrue(any("strands disk" in e for e in errors))
        self.assertTrue(any("stranded" in w for w in warnings))

    def test_fenced_node_must_not_hold_replicas(self):
        cfg = clean_config()
        cfg["fenced"] = ["data0"]
        errors, _ = validate_architecture(cfg)
        self.assertTrue(any("fenced node data0" in e for e in errors))

    def test_fencing_version_must_increase(self):
        self.assertEqual([], validate_fencing_event(3, 4))
        self.assertEqual([], validate_fencing_event(None, 1))
        self.assertTrue(validate_fencing_event(3, 3))
        self.assertTrue(validate_fencing_event(3, 2))
        cfg = clean_config()
        del cfg["fencing"]["data2"]
        errors, _ = validate_architecture(cfg)
        self.assertTrue(any("no fencing version" in e for e in errors))


if __name__ == "__main__":
    unittest.main()
