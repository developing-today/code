import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import secrets_plane_delta_refresh_guard as g


class T(unittest.TestCase):
    def test_0(self):
        r = dict(g.GOOD)
        r["refresh"] = "sometimes"
        self.assertTrue(g.validate(r), "refresh")

    def test_1(self):
        r = dict(g.GOOD)
        r["since_version"] = None
        self.assertTrue(g.validate(r), "since_version")

    def test_2(self):
        r = dict(g.GOOD)
        r["applied_version"] = 7
        self.assertTrue(g.validate(r), "applied_version")

    def test_3(self):
        r = dict(g.GOOD)
        r["peer_authenticated"] = False
        self.assertTrue(g.validate(r), "peer_authenticated")

    def test_4(self):
        r = dict(g.GOOD)
        r["put_stores"] = 1
        self.assertTrue(g.validate(r), "put_stores")

    def test_5(self):
        r = dict(g.GOOD)
        r["secret_value_logged"] = True
        self.assertTrue(g.validate(r), "secret_value_logged")

    def test_6(self):
        r = dict(g.GOOD)
        r["secret_name"] = ""
        self.assertTrue(g.validate(r), "secret_name")

    def test_7(self):
        r = dict(g.GOOD)
        r["revoked"] = True
        self.assertTrue(g.validate(r), "revoked")


if __name__ == "__main__":
    unittest.main()
