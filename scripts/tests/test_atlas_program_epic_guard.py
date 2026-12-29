import sys, os, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import atlas_program_epic_guard as M


class T(unittest.TestCase):
    def test_ok(self):
        r = M.validate(
            {
                "children": [{"id": 1, "labels": ["epic/atlas-program"]}],
                "corpora": [{"name": "n", "connector": "fs", "embedding_model": "m"}],
                "staging_index": True,
                "mcpx_query_surface": True,
                "eval_sets": True,
            }
        )
        self.assertEqual(r, [])

    def test_label(self):
        r = M.validate(
            {
                "children": [{"id": 2, "labels": ["epic/atlas"]}],
                "mcpx_query_surface": True,
                "eval_sets": True,
            }
        )
        self.assertTrue(any(x.startswith("missing-program-label:2") for x in r), r)

    def test_connector(self):
        r = M.validate(
            {
                "corpora": [{"name": "notes", "embedding_model": "m"}],
                "staging_index": True,
                "mcpx_query_surface": True,
                "eval_sets": True,
            }
        )
        self.assertTrue(any(x.startswith("no-connector:notes") for x in r), r)

    def test_model(self):
        r = M.validate(
            {
                "corpora": [{"name": "notes", "connector": "fs"}],
                "staging_index": True,
                "mcpx_query_surface": True,
                "eval_sets": True,
            }
        )
        self.assertTrue(any(x.startswith("no-model-identity:notes") for x in r), r)

    def test_staging(self):
        r = M.validate(
            {
                "corpora": [{"name": "n", "connector": "fs", "embedding_model": "m"}],
                "mcpx_query_surface": True,
                "eval_sets": True,
            }
        )
        self.assertTrue(any(x.startswith("no-staging-index") for x in r), r)

    def test_query(self):
        r = M.validate({"eval_sets": True})
        self.assertTrue(any(x.startswith("no-query-surface") for x in r), r)

    def test_eval(self):
        r = M.validate({"mcpx_query_surface": True})
        self.assertTrue(any(x.startswith("no-eval-oracle") for x in r), r)

    def test_early(self):
        r = M.validate(
            {
                "mcpx_query_surface": True,
                "eval_sets": True,
                "epic_closed": True,
                "children": [{"id": 9, "labels": ["epic/atlas-program"]}],
            }
        )
        self.assertTrue(any(x.startswith("epic-closed-early") for x in r), r)


if __name__ == "__main__":
    unittest.main()
