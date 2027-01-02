import sys, unittest
sys.path.insert(0, "src")
from id_search.graph_embed import GraphEmbed, Node

class T(unittest.TestCase):
    def setUp(self):
        self.g = GraphEmbed()
        self.g.add_node(Node("app1", "app", "Game", "h1", vector=[1, 0]))
        self.g.add_node(Node("user1", "user", "Bob", "h2", vector=[0.9, 0.1]))
        self.g.add_node(Node("lic", "license", "MIT", "h3", vector=[0, 1]))
        self.g.add_node(Node("secret1", "doc", "S", "h4", "secret", [1, 0]))
        self.g.add_edge("user1", "app1", "played")
        for i in range(20):
            self.g.add_node(Node(f"x{i}", "doc", vector=[0, 1]))
            self.g.add_edge(f"x{i}", "lic", "licensed")
    def test_embed_once_reuse(self):
        n = self.g.add_node(Node("app1copy", "app", content_hash="h1"))
        self.assertEqual(n.vector, [1, 0])
    def test_clearance_prefilter(self):
        ids = [i for i, _ in self.g.vector_search([1, 0], "public")]
        self.assertNotIn("secret1", ids)
    def test_hybrid_graph_expansion(self):
        ids = [i for i, _ in self.g.hybrid([1, 0], hops=1)]
        self.assertIn("user1", ids)
    def test_ubiquitous_dampened(self):
        out = dict(self.g.expand(["x0"], hops=1))
        self.assertLess(out["lic"], 0.5)
    def test_peer_envelope_and_merge(self):
        r = self.g.peer_query({"qvec": [1, 0], "clearance": "public",
                               "budget": {"hops": 1, "results": 5}, "seen_ids": ["app1"]})
        self.assertNotIn("app1", [h["id"] for h in r["hits"]])
        merged = GraphEmbed.merge_peer_results([r, r])
        self.assertTrue(merged)
    def test_atlas_adapter_optional(self):
        docs = self.g.export_atlas_docs()
        self.assertNotIn("secret1", [d["id"] for d in docs])
        self.g.import_atlas_hits([{"id": "new1", "kind": "doc"}])
        self.assertIn("new1", self.g.nodes)

if __name__ == "__main__":
    unittest.main()
