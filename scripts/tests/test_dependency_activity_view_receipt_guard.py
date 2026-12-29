import sys, unittest

sys.path.insert(0, "scripts")
import dependency_activity_view_receipt_guard as g


class T(unittest.TestCase):
    def good(self):
        return {k: True for k, _ in g.RULES}

    def test_0_blocker_graph_present(self):
        r = self.good()
        r["blocker_graph_present"] = False
        self.assertTrue(
            any(e.startswith("blocker_graph_present") for e in g.validate(r))
        )

    def test_1_source_cursor_recorded(self):
        r = self.good()
        r["source_cursor_recorded"] = False
        self.assertTrue(
            any(e.startswith("source_cursor_recorded") for e in g.validate(r))
        )

    def test_2_view_receipt_explicit(self):
        r = self.good()
        r["view_receipt_explicit"] = False
        self.assertTrue(
            any(e.startswith("view_receipt_explicit") for e in g.validate(r))
        )

    def test_3_recently_changed_bounded(self):
        r = self.good()
        r["recently_changed_bounded"] = False
        self.assertTrue(
            any(e.startswith("recently_changed_bounded") for e in g.validate(r))
        )

    def test_4_outcome_distinct_from_activity(self):
        r = self.good()
        r["outcome_distinct_from_activity"] = False
        self.assertTrue(
            any(e.startswith("outcome_distinct_from_activity") for e in g.validate(r))
        )

    def test_5_stale_cursor_named(self):
        r = self.good()
        r["stale_cursor_named"] = False
        self.assertTrue(any(e.startswith("stale_cursor_named") for e in g.validate(r)))

    def test_6_dependency_direction_declared(self):
        r = self.good()
        r["dependency_direction_declared"] = False
        self.assertTrue(
            any(e.startswith("dependency_direction_declared") for e in g.validate(r))
        )

    def test_7_partial_view_not_complete(self):
        r = self.good()
        r["partial_view_not_complete"] = False
        self.assertTrue(
            any(e.startswith("partial_view_not_complete") for e in g.validate(r))
        )

    def test_good_record_passes(self):
        self.assertEqual(g.validate(self.good()), [])

    def test_self_check(self):
        self.assertTrue(g.self_check())


if __name__ == "__main__":
    unittest.main()
