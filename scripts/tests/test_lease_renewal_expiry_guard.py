import sys, unittest

sys.path.insert(0, "scripts")
from lease_renewal_expiry_guard import validate, GOOD


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate(dict(GOOD)), [])

    def test_mut0(self):
        r = dict(GOOD)
        r["lease_token"] = ""
        self.assertTrue(validate(r))

    def test_mut1(self):
        r = dict(GOOD)
        r["fencing"] = 3
        self.assertTrue(validate(r))

    def test_mut2(self):
        r = dict(GOOD)
        r["now"] = 400
        self.assertTrue(validate(r))

    def test_mut3(self):
        r = dict(GOOD)
        r["action"] = "steal"
        self.assertTrue(validate(r))

    def test_mut4(self):
        r = dict(GOOD)
        r["session_id"] = ""
        self.assertTrue(validate(r))

    def test_mut5(self):
        r = dict(GOOD)
        r["heartbeat_age_s"] = 9999
        self.assertTrue(validate(r))

    def test_mut6(self):
        r = dict(GOOD)
        r["ownership_conflated"] = True
        self.assertTrue(validate(r))


if __name__ == "__main__":
    unittest.main()
