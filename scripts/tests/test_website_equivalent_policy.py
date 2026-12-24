import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from website_equivalent_policy import (SiteError, classify_ingestion,
                                       metadata_check,
                                       public_anonymous_gate)

class T(unittest.TestCase):
    def test_static_site_is_static_bundle(self):
        self.assertEqual(classify_ingestion({"static_assets": True}),
                         "static-bundle")
    def test_spa_needs_opaque_origin_and_declaration(self):
        spa = {"spa": True, "opaque_origin": True,
               "specialization": "web.dom"}
        self.assertEqual(classify_ingestion(spa), "sandboxed-spa")
        with self.assertRaises(SiteError):
            classify_ingestion({**spa, "opaque_origin": False})
        with self.assertRaises(SiteError):
            classify_ingestion({**spa, "specialization": None})
    def test_fetch_site_is_wrapper(self):
        self.assertEqual(classify_ingestion({"needs_fetch": True}),
                         "fetch-wrapper")
    def test_public_anonymous_needs_opt_in(self):
        self.assertFalse(public_anonymous_gate({})["allowed"])
    def test_capability_ceiling_enforced(self):
        gate = public_anonymous_gate(
            {"public_anonymous_opt_in": True,
             "anonymous_capabilities": ["spectate", "write"],
             "deep_link_routes": ["/"]})
        self.assertFalse(gate["allowed"])
    def test_spectator_with_routes_allowed(self):
        gate = public_anonymous_gate(
            {"public_anonymous_opt_in": True,
             "anonymous_capabilities": ["spectate"],
             "deep_link_routes": ["/", "/about"]})
        self.assertTrue(gate["allowed"])
    def test_metadata_missing_fields_named(self):
        check = metadata_check({"title": "x"})
        self.assertFalse(check["complete"])
        self.assertIn("atom_feed", check["missing"])

if __name__ == "__main__":
    unittest.main()
