import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from graphql_ast_caps import GraphqlCapError, admit

def field(name, **kw):
    return {"kind": "field", "name": name, **kw}

class T(unittest.TestCase):
    def test_admits_within_capability(self):
        doc = {"operation": "query", "selection": [
            field("world", selection=[field("title")])]}
        self.assertEqual(admit(doc, {"world", "title"})["fields"],
                         ["world", "title"])
    def test_mutation_refused(self):
        doc = {"operation": "mutation", "selection": [field("world")]}
        with self.assertRaises(GraphqlCapError):
            admit(doc, {"world"})
    def test_depth_cap(self):
        node = field("world")
        for _ in range(15):
            node = field("world", selection=[node])
        with self.assertRaises(GraphqlCapError):
            admit({"operation": "query", "selection": [node]}, {"world"})
    def test_field_and_alias_caps(self):
        many = [field("world", alias=f"a{i}") for i in range(60)]
        with self.assertRaises(GraphqlCapError):
            admit({"operation": "query", "selection": many}, {"world"})
    def test_fragment_cycle_refused(self):
        doc = {"operation": "query",
               "selection": [{"kind": "fragment_spread", "name": "A"}],
               "fragments": {"A": [{"kind": "fragment_spread",
                                    "name": "A"}]}}
        with self.assertRaises(GraphqlCapError):
            admit(doc, {"world"})
    def test_subscription_single_root(self):
        doc = {"operation": "subscription",
               "selection": [field("world"), field("title")]}
        with self.assertRaises(GraphqlCapError):
            admit(doc, {"world", "title"})
        ok = {"operation": "subscription", "selection": [field("world")]}
        self.assertEqual(admit(ok, {"world"})["operation"],
                         "subscription")
    def test_capability_refusal_indistinguishable(self):
        doc = {"operation": "query", "selection": [field("secret")]}
        with self.assertRaises(GraphqlCapError) as ctx:
            admit(doc, {"world"})
        self.assertNotIn("secret", str(ctx.exception))

if __name__ == "__main__":
    unittest.main()
