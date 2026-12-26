import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bedside_item_graph_guard import check_item_graph

ITEMS = [
    {"id": "a", "store": "s"},
    {"id": "b", "store": "s"},
    {"id": "c", "store": "t"},
]


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(
            check_item_graph(ITEMS, [{"parent": "a", "child": "b"}], {}), []
        )

    def test_cycle(self):
        f = check_item_graph(
            ITEMS, [{"parent": "a", "child": "b"}, {"parent": "b", "child": "a"}], {}
        )
        self.assertTrue(any(x.startswith("containment-cycle") for x in f))

    def test_cross_store(self):
        self.assertIn(
            "cross-store-unauthorized:a->c",
            check_item_graph(ITEMS, [{"parent": "a", "child": "c"}], {}),
        )

    def test_cross_store_authorized(self):
        self.assertEqual(
            check_item_graph(
                ITEMS, [{"parent": "a", "child": "c", "authorized": True}], {}
            ),
            [],
        )

    def test_split_lost_member(self):
        f = check_item_graph(
            ITEMS, [], {"split": {"members_before": ["a", "b"], "members_after": ["a"]}}
        )
        self.assertIn("split-lost-member:b", f)

    def test_category_orphan(self):
        self.assertIn(
            "category-delete-orphans-items",
            check_item_graph(ITEMS, [], {"category_delete": {"orphaned_items": ["a"]}}),
        )

    def test_bulk_partial(self):
        self.assertIn(
            "bulk-partial-not-explicit",
            check_item_graph(ITEMS, [], {"bulk": {"partial": True}}),
        )

    def test_annotation_retarget(self):
        self.assertIn(
            "annotation-silent-retarget:moved",
            check_item_graph(ITEMS, [], {"annotation_edit": {"outcome": "moved"}}),
        )


if __name__ == "__main__":
    unittest.main()
