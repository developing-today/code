import sys, unittest

sys.path.insert(0, "scripts")
from handoff_snapshot_freshness_guard import validate, GOOD


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate(dict(GOOD)), [])

    def test_mut0(self):
        r = dict(GOOD)
        r["snapshot_id"] = ""
        self.assertTrue(validate(r))

    def test_mut1(self):
        r = dict(GOOD)
        r["schema_version"] = None
        self.assertTrue(validate(r))

    def test_mut2(self):
        r = dict(GOOD)
        r["age_s"] = 999999
        self.assertTrue(validate(r))

    def test_mut3(self):
        r = dict(GOOD)
        r["content_hash"] = ""
        self.assertTrue(validate(r))

    def test_mut4(self):
        r = dict(GOOD)
        r["hash_mismatch"] = True
        self.assertTrue(validate(r))

    def test_mut5(self):
        r = dict(GOOD)
        r["secrets_included"] = True
        self.assertTrue(validate(r))

    def test_mut6(self):
        r = dict(GOOD)
        r["author"] = ""
        self.assertTrue(validate(r))


if __name__ == "__main__":
    unittest.main()
