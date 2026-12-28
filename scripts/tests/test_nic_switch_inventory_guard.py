import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from nic_switch_inventory_guard import evaluate

GOOD = {
    "core_machines": [{"name": "core-1", "nic_model": "CX7", "negotiated_gbps": 200}],
    "switch_inventory_recorded": True,
    "inventory_updated": True,
    "routing_doc_updated": True,
    "replication_assumed_gbps": 100,
}


def variant(**kw):
    import copy

    r = copy.deepcopy(GOOD)
    r.update(kw)
    return r


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(evaluate(GOOD), [])

    def test_dictated(self):
        self.assertTrue(
            any(
                "dictated" in f
                for f in evaluate(variant(dictated_claim_as_evidence=True))
            )
        )

    def test_no_machine(self):
        self.assertTrue(
            any("no core" in f for f in evaluate(variant(core_machines=[])))
        )

    def test_no_model(self):
        self.assertTrue(
            any(
                "model" in f
                for f in evaluate(
                    variant(core_machines=[{"name": "c", "negotiated_gbps": 200}])
                )
            )
        )

    def test_no_speed(self):
        self.assertTrue(
            any(
                "speed" in f
                for f in evaluate(
                    variant(core_machines=[{"name": "c", "nic_model": "CX7"}])
                )
            )
        )

    def test_docs(self):
        fs = evaluate(
            variant(
                switch_inventory_recorded=False,
                inventory_updated=False,
                routing_doc_updated=False,
            )
        )
        self.assertEqual(len([f for f in fs if "not" in f]), 3)

    def test_gap_unfiled(self):
        self.assertTrue(
            any("gap" in f for f in evaluate(variant(replication_assumed_gbps=400)))
        )

    def test_gap_filed(self):
        self.assertEqual(
            evaluate(variant(replication_assumed_gbps=400, gap_issue_filed=True)), []
        )


if __name__ == "__main__":
    unittest.main()
