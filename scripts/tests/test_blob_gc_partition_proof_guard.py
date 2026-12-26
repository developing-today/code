import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from blob_gc_partition_proof_guard import validate_proof

INV = ["a" * 64, "b" * 64]


def rec():
    return {
        "hosts": ["host-a", "host-b"],
        "backstop": "backstop-1",
        "partition_start": 100,
        "partition_end": 200,
        "gc_ran_at": 150,
        "healed": True,
        "premature_collections": 0,
        "gc_collected_count": 3,
        "post_heal_inventories": {
            "host-a": list(INV),
            "host-b": list(INV),
            "backstop-1": list(INV),
        },
    }


class T(unittest.TestCase):
    def test_proof_ok(self):
        self.assertEqual(validate_proof(rec()), [])

    def test_gc_after_heal_refused(self):
        self.assertTrue(validate_proof(dict(rec(), gc_ran_at=250)))

    def test_premature_collection_refused(self):
        self.assertTrue(validate_proof(dict(rec(), premature_collections=1)))

    def test_unrecorded_premature_refused(self):
        r = rec()
        del r["premature_collections"]
        self.assertTrue(validate_proof(r))

    def test_inventory_mismatch(self):
        r = rec()
        r["post_heal_inventories"]["host-b"] = ["a" * 64]
        self.assertTrue(validate_proof(r))

    def test_backstop_must_be_distinct(self):
        self.assertTrue(validate_proof(dict(rec(), backstop="host-a")))

    def test_unhealed_refused(self):
        self.assertTrue(validate_proof(dict(rec(), healed=False)))

    def test_vacuous_gc_refused(self):
        self.assertTrue(validate_proof(dict(rec(), gc_collected_count=0)))


if __name__ == "__main__":
    unittest.main()
