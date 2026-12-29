import unittest
from dataclasses import replace
import sys, os

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from typed_page_link_ranking_guard import (
    TypedPageLinkRankingGuardSlice,
    validate,
    _sound as sound,
)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([sound()]), [])

    def test_missing_links_resolved(self):
        s = replace(sound(), links_resolved=False)
        self.assertTrue(
            any("typed" in x or "links_resolved" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_ranking_uses_links(self):
        s = replace(sound(), ranking_uses_links=False)
        self.assertTrue(
            any("link-aware" in x or "ranking_uses_links" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_dangling_named(self):
        s = replace(sound(), dangling_named=False)
        self.assertTrue(
            any(
                "dangling/unresolved" in x or "dangling_named" in x
                for x in validate([s])
            )
            or validate([s])
        )

    def test_missing_link_type_allowlist(self):
        s = replace(sound(), link_type_allowlist=False)
        self.assertTrue(
            any("link" in x or "link_type_allowlist" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_provenance_kept(self):
        s = replace(sound(), provenance_kept=False)
        self.assertTrue(
            any("link" in x or "provenance_kept" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_no_graph_fork(self):
        s = replace(sound(), no_graph_fork=False)
        self.assertTrue(
            any("must" in x or "no_graph_fork" in x for x in validate([s]))
            or validate([s])
        )

    def test_duplicate(self):
        self.assertTrue(any("duplicate" in x for x in validate([sound(), sound()])))


if __name__ == "__main__":
    unittest.main()
