import sys, unittest

sys.path.insert(0, "scripts")
from crosswalk_census_drift_guard import check_crosswalk, _good


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_crosswalk(_good()), [])

    def test_bad_0(self):
        r = _good()
        r["rows"][0]["owner"] = None
        r["census_total"] = 1
        self.assertTrue(check_crosswalk(r), "unmapped")

    def test_bad_1(self):
        r = _good()
        r["rows"].append({"requirement": "r1", "owner": "c"})
        self.assertTrue(check_crosswalk(r), "double mapped")

    def test_bad_2(self):
        r = _good()
        r["census_total"] = 99
        self.assertTrue(check_crosswalk(r), "count mismatch")

    def test_bad_3(self):
        r = _good()
        r["census_version"] = 8
        self.assertTrue(check_crosswalk(r), "census drift unnamed")

    def test_bad_4(self):
        r = _good()
        r.pop("generated_from")
        self.assertTrue(check_crosswalk(r), "no source")

    def test_bad_5(self):
        r = _good()
        r["rows"] = []
        self.assertTrue(check_crosswalk(r), "empty rows")

    def test_bad_6(self):
        r = _good()
        r.pop("census_total")
        self.assertTrue(check_crosswalk(r), "missing total")


if __name__ == "__main__":
    unittest.main()
