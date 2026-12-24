import sys, pathlib, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from idcap_chain import *


class T(unittest.TestCase):
    def test_containment(self):
        a = Area("ns", ("docs",), 0, 100)
        b = Area("ns", ("docs", "x"), 10, 50)
        self.assertTrue(a.contains(b))
        self.assertFalse(b.contains(a))
        self.assertFalse(a.contains(Area("other", ("docs",), 0, 10)))

    def test_intersect(self):
        i = Area("ns", ("docs",), 0, 100).intersect(Area("ns", ("docs", "x"), 50, 200))
        self.assertEqual(
            (i.path_prefix, i.time_start, i.time_end), (("docs", "x"), 50, 100)
        )
        self.assertIsNone(
            Area("ns", ("a",), 0, 10).intersect(Area("ns", ("b",), 0, 10))
        )
        self.assertIsNone(
            Area("ns", ("a",), 0, 10).intersect(Area("ns", ("a",), 10, 20))
        )

    def test_attenuation_only(self):
        c = CapChain(Grant("root", "alice", Area("ns", ("docs",), 0, 100)))
        c.delegate("alice", "bob", Area("ns", ("docs", "x"), 0, 50))
        with self.assertRaises(CapError):
            c.delegate("bob", "carol", Area("ns", ("docs",), 0, 50))
        with self.assertRaises(CapError):
            c.delegate("alice", "carol", Area("ns", ("docs",), 0, 50))
        self.assertTrue(c.verify())

    def test_owned_area_rules(self):
        owned = Area("ns", ("mine",), 0, 100, communal=False, owner="alice")
        c = CapChain(Grant("root", "alice", owned))
        with self.assertRaises(CapError):
            c.delegate("alice", "bob", Area("ns", ("mine", "x"), 0, 50, communal=True))
        c.delegate(
            "alice",
            "bob",
            Area("ns", ("mine", "x"), 0, 50, communal=False, owner="alice"),
        )
        with self.assertRaises(CapError):
            c.delegate(
                "bob",
                "carol",
                Area("ns", ("mine", "x"), 0, 50, communal=False, owner="alice"),
            )

    def test_area_validation(self):
        with self.assertRaises(CapError):
            Area("ns", ("a",), 50, 50)
        with self.assertRaises(CapError):
            Area("ns", ("a/b",), 0, 10)
        with self.assertRaises(CapError):
            Area("ns", ("a",), 0, 10, communal=False)

    def test_revocation_conventions(self):
        log = RevocationLog()
        log.revoke_id("g1")
        log.revoke_prefix("ns", ("docs", "a"))
        self.assertFalse(log.is_live("g1", Area("ns", ("z",), 0, 10)))
        self.assertFalse(log.is_live("g2", Area("ns", ("docs", "a", "x"), 0, 10)))
        self.assertTrue(log.is_live("g3", Area("ns", ("docs", "b"), 0, 10)))

    def test_prunable(self):
        log = RevocationLog()
        log.revoke_prefix("ns", ("docs",))
        grants = {
            "g1": Area("ns", ("docs", "a"), 0, 10),
            "g2": Area("ns", ("pics",), 0, 10),
        }
        self.assertEqual(log.prunable(grants), ["g1"])


if __name__ == "__main__":
    unittest.main()
