import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import design_mill_surface_parity_guard as g


class T(unittest.TestCase):
    def test_0(self):
        r = dict(g.GOOD)
        r["surfaces"] = ["opencode"]
        self.assertTrue(g.validate(r), "surfaces")

    def test_1(self):
        r = dict(g.GOOD)
        r["per_surface_fork"] = True
        self.assertTrue(g.validate(r), "per_surface_fork")

    def test_2(self):
        r = dict(g.GOOD)
        r["shared_contract"] = ""
        self.assertTrue(g.validate(r), "shared_contract")

    def test_3(self):
        r = dict(g.GOOD)
        r["surface_divergence"] = True
        r["divergence_recorded"] = False
        self.assertTrue(g.validate(r), "surface_divergence")

    def test_4(self):
        r = dict(g.GOOD)
        r["acceptance_per_surface"] = False
        self.assertTrue(g.validate(r), "acceptance_per_surface")

    def test_5(self):
        r = dict(g.GOOD)
        r["implementation_children"] = []
        self.assertTrue(g.validate(r), "implementation_children")

    def test_6(self):
        r = dict(g.GOOD)
        r["epic_close"] = True
        self.assertTrue(g.validate(r), "epic_close")

    def test_7(self):
        r = dict(g.GOOD)
        r["stale_surface"] = True
        r["staleness_named"] = False
        self.assertTrue(g.validate(r), "stale_surface")


if __name__ == "__main__":
    unittest.main()
