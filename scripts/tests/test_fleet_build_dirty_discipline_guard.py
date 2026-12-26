import copy, importlib.util, pathlib, unittest

spec = importlib.util.spec_from_file_location(
    "g",
    pathlib.Path(__file__).resolve().parents[1]
    / "fleet_build_dirty_discipline_guard.py",
)
g = importlib.util.module_from_spec(spec)
spec.loader.exec_module(g)


class T(unittest.TestCase):
    def good(self):
        self.assertEqual(g.validate(copy.deepcopy(g.GOOD)), [])

    def test_0(self):
        r = copy.deepcopy(g.GOOD)
        r["unit_dir"] = None
        self.assertTrue(g.validate(r), r)

    def test_1(self):
        r = copy.deepcopy(g.GOOD)
        r["tree_dirty"] = True
        self.assertTrue(g.validate(r), r)

    def test_2(self):
        r = copy.deepcopy(g.GOOD)
        r["deploy_dir_dirty"] = True
        self.assertTrue(g.validate(r), r)

    def test_3(self):
        r = copy.deepcopy(g.GOOD)
        r["version"] = None
        self.assertTrue(g.validate(r), r)

    def test_4(self):
        r = copy.deepcopy(g.GOOD)
        r["existing_versions"] = ["api-1.2.3+local.1"]
        self.assertTrue(g.validate(r), r)

    def test_5(self):
        r = copy.deepcopy(g.GOOD)
        r.update(mode="dirty", version_marked_dirty=True)
        self.assertTrue(g.validate(r), r)

    def test_6(self):
        r = copy.deepcopy(g.GOOD)
        r["mode"] = "commit"
        self.assertTrue(g.validate(r), r)

    def test_7(self):
        r = copy.deepcopy(g.GOOD)
        r.update(tree_dirty=True, mode="dirty", version_marked_dirty=False)
        self.assertTrue(g.validate(r), r)


if __name__ == "__main__":
    unittest.main()
