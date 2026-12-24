import hashlib, json, sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from notion_import_policy import (ImportError_, fidelity_manifest,
                                  plan_import, refuse_non_goal,
                                  resolve_read_authority, rewrite_links,
                                  to_ir)

def digest(title, blocks):
    return hashlib.sha256(
        json.dumps([title, blocks]).encode()).hexdigest()

class T(unittest.TestCase):
    def test_ir_preserves_identity_provenance_raw(self):
        item = to_ir({"id": "p1", "title": "T", "raw": {"x": 1},
                      "reader": "export"})
        self.assertEqual(item["source_id"], "p1")
        self.assertEqual(item["provenance"]["reader"], "export")
        self.assertEqual(item["raw"], {"x": 1})
    def test_page_without_id_refused(self):
        with self.assertRaises(ImportError_):
            to_ir({"title": "no id"})
    def test_repeat_import_zero_zero(self):
        item = to_ir({"id": "p1", "title": "T", "blocks": ["a"]})
        plan = plan_import({"p1": digest("T", ["a"])}, [item])
        self.assertEqual(plan["creates"], [])
        self.assertEqual(plan["updates"], [])
        self.assertEqual(plan["unchanged"], ["p1"])
    def test_create_and_update_split(self):
        items = [to_ir({"id": "p1", "title": "T2", "blocks": []}),
                 to_ir({"id": "p2", "title": "N", "blocks": []})]
        plan = plan_import({"p1": digest("T", [])}, items)
        self.assertEqual(plan["updates"], ["p1"])
        self.assertEqual(plan["creates"], ["p2"])
    def test_link_rewriting(self):
        item = to_ir({"id": "p1", "links": ["p2", "ext"]})
        out = rewrite_links(item, {"p2": "obj-2"})
        self.assertEqual(out["links"], [{"ref": "obj-2"}])
        self.assertEqual(out["external"], ["ext"])
    def test_fidelity_manifest_names_drops(self):
        man = fidelity_manifest([{}], [{"page": "p1",
                                        "feature": "database-views"}])
        self.assertFalse(man["lossless"])
        self.assertEqual(man["dropped"][0]["reason"], "v1 non-goal")
        with self.assertRaises(ImportError_):
            fidelity_manifest([], [{"feature": "x"}])
    def test_authority_order_and_no_grants(self):
        self.assertEqual(resolve_read_authority(
            user_default="members", server_config="public")["from"],
            "user-default")
        out = resolve_read_authority(notion_sharing="anyone-with-link")
        self.assertEqual(out["rule"], "public")
        self.assertEqual(out["grants_created"], 0)
        with self.assertRaises(ImportError_):
            refuse_non_goal("two-way-sync")

if __name__ == "__main__":
    unittest.main()
