import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from id_research_fanout_guard import check_plan, CORPUS_SOURCES

GOOD = {"phases_done": [0], "corpus_sources_mined": list(CORPUS_SOURCES)}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_plan(GOOD), [])

    def test_unknown_phase(self):
        self.assertTrue(any("unknown" in f for f in check_plan({"phases_done": [9]})))

    def test_out_of_order(self):
        self.assertTrue(any("before" in f for f in check_plan({"phases_done": [2]})))

    def test_closes_early(self):
        self.assertTrue(
            any("Refs" in f for f in check_plan({**GOOD, "pr_closes_programme": True}))
        )

    def test_parallel_list(self):
        self.assertTrue(
            any(
                "parallel" in f
                for f in check_plan({**GOOD, "parallel_inventory_list": True})
            )
        )

    def test_corpus_missing(self):
        self.assertTrue(
            any(
                "mine all" in f
                for f in check_plan(
                    {"phases_done": [0], "corpus_sources_mined": ["markdown"]}
                )
            )
        )

    def test_tracks_incomplete(self):
        f = check_plan(
            {
                "phases_done": [0, 1],
                "corpus_sources_mined": list(CORPUS_SOURCES),
                "tracks": {},
            }
        )
        self.assertEqual(len(f), 27)

    def test_rejected_reproposed(self):
        self.assertTrue(
            any(
                "re-proposed" in f
                for f in check_plan({**GOOD, "rejected_ideas_reproposed": True})
            )
        )


if __name__ == "__main__":
    unittest.main()
