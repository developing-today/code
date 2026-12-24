import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from cluster_first_node_ranking import (  # noqa: E402
    CONSUMING_EPICS,
    example_machines,
    rank_first_nodes,
)

KWARGS = {
    "roadmap_record_path": "planning/roadmaps/basement-cluster.md",
    "linked_epics": CONSUMING_EPICS,
}


class ClusterFirstNodeRankingTest(unittest.TestCase):
    def setUp(self):
        self.machines = example_machines()

    def test_identical_group_ranks_before_odd_machine(self):
        ranked, findings = rank_first_nodes(self.machines, 3, **KWARGS)
        self.assertEqual(findings, [])
        self.assertEqual([r["name"] for r in ranked], ["bravo", "alpha", "charlie"])

    def test_990_pro_count_breaks_group_tie(self):
        alpha = next(m for m in self.machines if m["name"] == "alpha")
        alpha["drives"].append(
            {
                "model": "Samsung 990 Pro",
                "interface": "nvme",
                "capacity_tb": 2,
                "health": "passed",
            }
        )
        ranked, _ = rank_first_nodes(self.machines, 3, **KWARGS)
        self.assertEqual(ranked[0]["name"], "alpha")
        self.assertEqual(ranked[0]["samsung_990_pro_count"], 2)

    def test_condition_breaks_remaining_tie(self):
        for machine in self.machines:
            machine["condition_score"] = 50
        charlie = next(m for m in self.machines if m["name"] == "charlie")
        charlie["condition_score"] = 51
        ranked, _ = rank_first_nodes(self.machines, 3, **KWARGS)
        self.assertEqual(ranked[0]["name"], "charlie")

    def test_incomplete_inventory_refuses_to_rank(self):
        self.machines[0]["inventory_complete"] = False
        ranked, findings = rank_first_nodes(self.machines, 3, **KWARGS)
        self.assertIsNone(ranked)
        self.assertTrue(any("inventory is incomplete" in f for f in findings))

    def test_incomplete_nic_facts_refuse_to_rank(self):
        self.machines[1]["nic_complete"] = False
        ranked, findings = rank_first_nodes(self.machines, 3, **KWARGS)
        self.assertIsNone(ranked)
        self.assertTrue(any("NIC/switch" in f for f in findings))

    def test_count_must_be_three_to_five(self):
        for count in (2, 6):
            ranked, findings = rank_first_nodes(self.machines, count, **KWARGS)
            self.assertIsNone(ranked)
            self.assertTrue(any("between 3 and 5" in f for f in findings))

    def test_publication_needs_record_and_epic_links(self):
        ranked, findings = rank_first_nodes(
            self.machines, 3, roadmap_record_path="", linked_epics={1085}
        )
        self.assertIsNone(ranked)
        self.assertTrue(any("roadmap_record_path" in f for f in findings))
        self.assertTrue(any("not linked" in f for f in findings))


if __name__ == "__main__":
    unittest.main()
