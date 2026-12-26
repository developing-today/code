import copy, importlib.util, pathlib, unittest

spec = importlib.util.spec_from_file_location(
    "g",
    pathlib.Path(__file__).resolve().parents[1] / "actions_fleet_bootstrap_guard.py",
)
g = importlib.util.module_from_spec(spec)
spec.loader.exec_module(g)


class T(unittest.TestCase):
    def good(self):
        self.assertEqual(g.validate(copy.deepcopy(g.GOOD)), [])

    def test_0(self):
        r = copy.deepcopy(g.GOOD)
        r["obtain_ways"] = ["compile-ref"]
        self.assertTrue(g.validate(r), r)

    def test_1(self):
        r = copy.deepcopy(g.GOOD)
        r["repo_secrets"] = [
            "ONEPASSWORD_ACCESS_TOKEN",
            "BITWARDEN_ACCESS_TOKEN",
            "EXTRA",
        ]
        self.assertTrue(g.validate(r), r)

    def test_2(self):
        r = copy.deepcopy(g.GOOD)
        r["repo_secrets"] = ["GITHUB_PAT"]
        self.assertTrue(g.validate(r), r)

    def test_3(self):
        r = copy.deepcopy(g.GOOD)
        r["exclusions_via_env"] = True
        self.assertTrue(g.validate(r), r)

    def test_4(self):
        r = copy.deepcopy(g.GOOD)
        r["exclusions_in_derivation"] = False
        self.assertTrue(g.validate(r), r)

    def test_5(self):
        r = copy.deepcopy(g.GOOD)
        r["action_deploys"] = True
        self.assertTrue(g.validate(r), r)

    def test_6(self):
        r = copy.deepcopy(g.GOOD)
        r["pinned_sha256"] = None
        self.assertTrue(g.validate(r), r)

    def test_7(self):
        r = copy.deepcopy(g.GOOD)
        r["artifact_ref"] = "other"
        self.assertTrue(g.validate(r), r)


if __name__ == "__main__":
    unittest.main()
