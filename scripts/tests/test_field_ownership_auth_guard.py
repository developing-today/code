import sys, unittest

sys.path.insert(0, "scripts")
from field_ownership_auth_guard import validate, GOOD


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate(dict(GOOD)), [])

    def test_mut0(self):
        r = dict(GOOD)
        r["principal_authenticated"] = False
        self.assertTrue(validate(r))

    def test_mut1(self):
        r = dict(GOOD)
        r["capability"] = ""
        self.assertTrue(validate(r))

    def test_mut2(self):
        r = dict(GOOD)
        r["scope"] = "all"
        self.assertTrue(validate(r))

    def test_mut3(self):
        r = dict(GOOD)
        r["writer"] = "other"
        self.assertTrue(validate(r))

    def test_mut4(self):
        r = dict(GOOD)
        r["expected_version"] = None
        self.assertTrue(validate(r))

    def test_mut5(self):
        r = dict(GOOD)
        r["reason"] = ""
        self.assertTrue(validate(r))

    def test_mut6(self):
        r = dict(GOOD)
        r["op_id"] = ""
        self.assertTrue(validate(r))


if __name__ == "__main__":
    unittest.main()
