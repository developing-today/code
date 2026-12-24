import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import mcpx_docs_platform_guard as guard


class PlatformGuardTest(unittest.TestCase):
    def plan(self):
        return copy.deepcopy(guard.GOOD_PLAN)

    def test_good_plan_clean(self):
        self.assertEqual(guard.evaluate(self.plan()), [])

    def test_order_enforced(self):
        p = self.plan()
        p["steps"] = ["generator", "subdomain", "pages-deploy", "agent-twin"]
        self.assertTrue(any("order" in f for f in guard.evaluate(p)))

    def test_generator_required(self):
        p = self.plan()
        p["generator"] = ""
        self.assertTrue(any("generator" in f for f in guard.evaluate(p)))

    def test_mkdocs_material_excluded(self):
        p = self.plan()
        p["generator"] = "mkdocs-material"
        self.assertTrue(any("excluded" in f for f in guard.evaluate(p)))

    def test_subdomain_before_pages_refused(self):
        p = self.plan()
        p["subdomain_before_pages_enabled"] = True
        self.assertTrue(any("Pages" in f for f in guard.evaluate(p)))

    def test_ci_artifact_deploy_required(self):
        p = self.plan()
        p["deploy_via_ci_artifact"] = False
        self.assertTrue(any("artifact" in f for f in guard.evaluate(p)))

    def test_cname_and_https_required(self):
        p = self.plan()
        p["explicit_cname_overrides_wildcard"] = False
        p["https_enforced"] = False
        self.assertEqual(len(guard.evaluate(p)), 2)

    def test_agent_twin_complete(self):
        p = self.plan()
        p["agent_twin"] = {
            "md_beside_every_html": False,
            "llms_txt": False,
            "bot_home_install_prompt": False,
        }
        self.assertEqual(len(guard.evaluate(p)), 3)


if __name__ == "__main__":
    unittest.main()
