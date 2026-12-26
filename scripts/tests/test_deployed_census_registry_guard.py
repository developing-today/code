import copy, importlib.util, pathlib, unittest

spec = importlib.util.spec_from_file_location(
    "g",
    pathlib.Path(__file__).resolve().parents[1] / "deployed_census_registry_guard.py",
)
g = importlib.util.module_from_spec(spec)
spec.loader.exec_module(g)


class T(unittest.TestCase):
    def good(self):
        self.assertEqual(g.validate(copy.deepcopy(g.GOOD)), [])

    def test_0(self):
        r = copy.deepcopy(g.GOOD)
        r["planes_verified"] = ["cloudflare"]
        self.assertTrue(g.validate(r), r)

    def test_1(self):
        r = copy.deepcopy(g.GOOD)
        r["registry_path"] = None
        self.assertTrue(g.validate(r), r)

    def test_2(self):
        r = copy.deepcopy(g.GOOD)
        r["census_at"] = None
        self.assertTrue(g.validate(r), r)

    def test_3(self):
        r = copy.deepcopy(g.GOOD)
        r["entries"] = [{"id": "a", "plane": "turso", "classification": "unknown"}]
        self.assertTrue(g.validate(r), r)

    def test_4(self):
        r = copy.deepcopy(g.GOOD)
        r["entries"] = [{"id": "a", "plane": "turso", "classification": "controlled"}]
        self.assertTrue(g.validate(r), r)

    def test_5(self):
        r = copy.deepcopy(g.GOOD)
        r["entries"] = [
            {
                "id": "a",
                "plane": "mars",
                "classification": "controlled",
                "iac_source": "x",
            }
        ]
        self.assertTrue(g.validate(r), r)

    def test_6(self):
        r = copy.deepcopy(g.GOOD)
        r["entries"] = [
            {
                "id": "a",
                "plane": "turso",
                "classification": "uncontrolled",
                "counted_as_controlled": True,
            }
        ]
        self.assertTrue(g.validate(r), r)

    def test_7(self):
        r = copy.deepcopy(g.GOOD)
        r["entries"] = [
            {
                "id": "a",
                "plane": "turso",
                "classification": "controlled",
                "iac_source": "x",
            },
            {
                "id": "a",
                "plane": "github",
                "classification": "controlled",
                "iac_source": "y",
            },
        ]
        self.assertTrue(g.validate(r), r)


if __name__ == "__main__":
    unittest.main()
