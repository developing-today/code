import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from typed_dependency_graph import DependencyGraph, FieldAuthority, GraphError


class TypedDependencyGraphTest(unittest.TestCase):
    def test_hard_blocker_gates_eligibility(self):
        g = DependencyGraph()
        g.add_edge("a", "blocks", "b")
        self.assertFalse(g.eligible("b"))
        g.mark_done("a")
        self.assertTrue(g.eligible("b"))

    def test_advisory_edges_never_block(self):
        g = DependencyGraph()
        g.add_edge("a", "related_to", "b")
        g.add_edge("a", "parent_of", "b")
        self.assertTrue(g.eligible("b"))

    def test_hard_cycle_refused(self):
        g = DependencyGraph()
        g.add_edge("a", "blocks", "b")
        g.add_edge("b", "blocks", "c")
        with self.assertRaises(GraphError):
            g.add_edge("c", "blocks", "a")

    def test_blocker_inherits_urgency(self):
        g = DependencyGraph(urgency={"a": 10, "b": 90})
        g.add_edge("a", "blocks", "b")
        self.assertEqual(g.effective_urgency("a"), 90)
        self.assertEqual(g.effective_urgency("b"), 90)

    def test_resolved_edge_kept_as_history(self):
        g = DependencyGraph()
        g.add_edge("a", "blocks", "b")
        g.resolve_edge("a", "blocks", "b")
        self.assertTrue(g.eligible("b"))
        self.assertEqual(len(g.edges), 1)
        self.assertTrue(g.edges[0].resolved)

    def test_unknown_and_self_edges_refused(self):
        g = DependencyGraph()
        with self.assertRaises(GraphError):
            g.add_edge("a", "wants", "b")
        with self.assertRaises(GraphError):
            g.add_edge("a", "blocks", "a")

    def test_no_bidirectional_title_mirroring(self):
        fa = FieldAuthority("queue title", "summary")
        fa.remote_title_changed("renamed remotely")
        self.assertEqual(fa.queue_title, "queue title")

    def test_managed_section_optimistic_concurrency(self):
        fa = FieldAuthority("t", "s")
        self.assertEqual(fa.mirror_managed_section("v1", 0), 1)
        with self.assertRaises(GraphError):
            fa.mirror_managed_section("stale write", 0)
        self.assertEqual(fa.append_journal("note"), 1)
        with self.assertRaises(GraphError):
            fa.append_journal("  ")


if __name__ == "__main__":
    unittest.main()
