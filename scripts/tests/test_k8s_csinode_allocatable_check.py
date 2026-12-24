import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_csinode_allocatable_check import check_node, count_node_volumes, driver_limits

NODE = {
    "spec": {
        "drivers": [
            {"name": "ebs.csi.aws.com", "allocatable": {"count": 2}},
            {"name": "efs.csi.aws.com"},
        ]
    }
}


def pods(*volumes):
    return [{"volumes": [{"driver": d, "claim": c} for d, c in volumes]}]


class CsiNodeAllocatableTest(unittest.TestCase):
    def test_within_limit_ok(self):
        self.assertTrue(
            check_node(NODE, pods(("ebs.csi.aws.com", "a"), ("ebs.csi.aws.com", "b")))[
                "ok"
            ]
        )

    def test_shared_volume_counts_once(self):
        many = pods(("ebs.csi.aws.com", "a")) * 5
        self.assertTrue(check_node(NODE, many)["ok"])
        self.assertEqual(len(count_node_volumes(many)["ebs.csi.aws.com"]), 1)

    def test_over_limit_flagged(self):
        result = check_node(
            NODE,
            pods(
                ("ebs.csi.aws.com", "a"),
                ("ebs.csi.aws.com", "b"),
                ("ebs.csi.aws.com", "c"),
            ),
        )
        self.assertFalse(result["ok"])

    def test_omitted_count_is_unbounded_not_zero(self):
        many = pods(*[("efs.csi.aws.com", f"c{i}") for i in range(50)])
        self.assertTrue(check_node(NODE, many)["ok"])
        self.assertIsNone(driver_limits(NODE)["efs.csi.aws.com"])

    def test_unknown_driver_flagged(self):
        self.assertFalse(check_node(NODE, pods(("mystery.csi.io", "a")))["ok"])

    def test_bad_count_flagged(self):
        node = {"spec": {"drivers": [{"name": "d", "allocatable": {"count": -1}}]}}
        self.assertFalse(check_node(node, pods(("d", "a")))["ok"])

    def test_topology_keys_must_be_node_labels(self):
        keys = {"ebs.csi.aws.com": ["topology.ebs.csi.aws.com/zone"]}
        self.assertFalse(check_node(NODE, [], node_labels={}, topology_keys=keys)["ok"])
        self.assertTrue(
            check_node(
                NODE,
                [],
                node_labels={"topology.ebs.csi.aws.com/zone": "a"},
                topology_keys=keys,
            )["ok"]
        )


if __name__ == "__main__":
    unittest.main()
