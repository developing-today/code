import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from atlas_surface_credential_guard import check_plan, SURFACES


def good():
    s = {}
    for n in SURFACES:
        s[n] = {
            "agent_id": f"a-{n}",
            "secret_name": f"S_{n}",
            "ceiling": "internal",
            "corpus_scope": ["code"],
            "config_includes_atlas": True,
            "probe": {
                "positive_hit": True,
                "provenance": True,
                "audit_agent_id": f"a-{n}",
                "above_ceiling_refused": True,
                "out_of_scope_refused": True,
            },
        }
    return {"surfaces": s}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_plan(good()), [])

    def test_missing_surface(self):
        p = good()
        del p["surfaces"]["openclaw"]
        self.assertTrue(any("openclaw" in f for f in check_plan(p)))

    def test_shared_agent(self):
        p = good()
        p["surfaces"]["opencode"]["agent_id"] = "a-openclaw"
        p["surfaces"]["opencode"]["probe"]["audit_agent_id"] = "a-openclaw"
        self.assertTrue(any("share agent" in f for f in check_plan(p)))

    def test_shared_secret(self):
        p = good()
        p["surfaces"]["opencode"]["secret_name"] = "S_openclaw"
        self.assertTrue(any("share credential" in f for f in check_plan(p)))

    def test_secret_value(self):
        p = good()
        p["surfaces"]["openclaw"]["secret_value_present"] = True
        self.assertTrue(any("by name only" in f for f in check_plan(p)))

    def test_config_lacks_atlas(self):
        p = good()
        p["surfaces"]["openclaw"]["config_includes_atlas"] = False
        self.assertTrue(any("lacks the atlas" in f for f in check_plan(p)))

    def test_negatives_missing(self):
        p = good()
        p["surfaces"]["openclaw"]["probe"]["above_ceiling_refused"] = False
        p["surfaces"]["openclaw"]["probe"]["out_of_scope_refused"] = False
        self.assertEqual(len([f for f in check_plan(p) if "negative" in f]), 2)

    def test_wider_cache(self):
        p = good()
        p["surfaces"]["openclaw"]["probe"]["wider_scope_cache_served"] = True
        self.assertTrue(any("wider scope" in f for f in check_plan(p)))


if __name__ == "__main__":
    unittest.main()
