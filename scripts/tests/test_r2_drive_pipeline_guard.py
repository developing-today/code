import copy, importlib.util, pathlib, unittest

spec = importlib.util.spec_from_file_location(
    "g", pathlib.Path(__file__).resolve().parents[1] / "r2_drive_pipeline_guard.py"
)
g = importlib.util.module_from_spec(spec)
spec.loader.exec_module(g)


class T(unittest.TestCase):
    def good(self):
        self.assertEqual(g.validate(copy.deepcopy(g.GOOD)), [])

    def test_0(self):
        r = copy.deepcopy(g.GOOD)
        r["default_sink"] = "drive"
        self.assertTrue(g.validate(r), r)

    def test_1(self):
        r = copy.deepcopy(g.GOOD)
        r["archive_sink"] = "r2"
        self.assertTrue(g.validate(r), r)

    def test_2(self):
        r = copy.deepcopy(g.GOOD)
        r["wired_systems"] = ["pm-data"]
        self.assertTrue(g.validate(r), r)

    def test_3(self):
        r = copy.deepcopy(g.GOOD)
        r["direct_to_drive"] = True
        self.assertTrue(g.validate(r), r)

    def test_4(self):
        r = copy.deepcopy(g.GOOD)
        r["archive_checksum_verified"] = False
        self.assertTrue(g.validate(r), r)

    def test_5(self):
        r = copy.deepcopy(g.GOOD)
        r["dependency_landed_or_waived"] = False
        self.assertTrue(g.validate(r), r)

    def test_6(self):
        r = copy.deepcopy(g.GOOD)
        r["retry_and_dead_letter"] = False
        self.assertTrue(g.validate(r), r)

    def test_7(self):
        r = copy.deepcopy(g.GOOD)
        r["retention_policy"] = None
        self.assertTrue(g.validate(r), r)


if __name__ == "__main__":
    unittest.main()
