import copy, os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import capability_gateway_replay_guard as g


class T(unittest.TestCase):
    def base(self):
        return copy.deepcopy(g.GOOD)

    def test_good(self):
        self.assertEqual(g.validate(self.base()), [])

    def test_no_jti_cache(self):
        r = self.base()
        r["jti_cache"] = False
        self.assertTrue(
            any("jti replay cache" in x for x in g.validate(r)), g.validate(r)
        )

    def test_replay_accepted(self):
        r = self.base()
        r["replayed_jti_refused"] = False
        self.assertTrue(any("replayed jti" in x for x in g.validate(r)), g.validate(r))

    def test_skew_too_wide(self):
        r = self.base()
        r["max_clock_skew_s"] = 3600
        self.assertTrue(any("clock skew" in x for x in g.validate(r)), g.validate(r))

    def test_skew_ok_edge(self):
        r = self.base()
        r["max_clock_skew_s"] = 300
        self.assertEqual(g.validate(r), [])

    def test_no_method_uri(self):
        r = self.base()
        r["binds_method_uri"] = False
        self.assertTrue(
            any("method and URI" in x for x in g.validate(r)), g.validate(r)
        )

    def test_deep_role(self):
        r = self.base()
        r["role_depth"] = 3
        self.assertTrue(any("depth" in x for x in g.validate(r)), g.validate(r))

    def test_fragment_logged(self):
        r = self.base()
        r["fragment_logged"] = True
        self.assertTrue(any("fragment" in x for x in g.validate(r)), g.validate(r))


if __name__ == "__main__":
    unittest.main()
