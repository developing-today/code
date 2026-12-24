import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import roc_catalogue_example_guard as g

GOOD = {
    "name": "id-cards",
    "in_inventory": True,
    "example_path": "examples/cards/main.roc",
    "example_imports": ["id-cards.Cards", "id-cards"],
    "conformance_claim": True,
    "verified_run": "123",
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.evaluate([GOOD]), [])

    def test_inventory_no_example(self):
        self.assertTrue(
            any(
                "without a consumer" in f
                for f in g.evaluate(
                    [
                        dict(
                            GOOD,
                            example_path=None,
                            example_imports=[],
                            conformance_claim=False,
                            verified_run=None,
                        )
                    ]
                )
            )
        )

    def test_orphan_example(self):
        self.assertTrue(
            any(
                "orphan" in f or "without inventory" in f
                for f in g.evaluate([dict(GOOD, in_inventory=False)])
            )
        )

    def test_unresolved_import(self):
        self.assertTrue(
            any(
                "does not resolve" in f
                for f in g.evaluate([dict(GOOD, example_imports=["id-other.X"])])
            )
        )

    def test_prefix_lookalike_import(self):
        self.assertTrue(
            any(
                "does not resolve" in f
                for f in g.evaluate([dict(GOOD, example_imports=["id-cards2.X"])])
            )
        )

    def test_unpinned_claim(self):
        self.assertTrue(
            any("pinned" in f for f in g.evaluate([dict(GOOD, verified_run=None)]))
        )

    def test_run_without_example(self):
        fs = g.evaluate(
            [dict(GOOD, example_path=None, example_imports=[], conformance_claim=False)]
        )
        self.assertTrue(any("without an example" in f for f in fs))

    def test_duplicate_and_unnamed(self):
        fs = g.evaluate([GOOD, GOOD, {}])
        self.assertTrue(any("duplicate" in f for f in fs))
        self.assertTrue(any("unnamed" in f for f in fs))


if __name__ == "__main__":
    unittest.main()
