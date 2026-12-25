import copy, os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import embedded_secrets_fallback_guard as g


class T(unittest.TestCase):
    def base(self):
        return copy.deepcopy(g.GOOD)

    def test_good(self):
        self.assertEqual(g.validate(self.base()), [])

    def test_default_on(self):
        r = self.base()
        r["default_on"] = True
        self.assertTrue(any("opt-in" in x for x in g.validate(r)), g.validate(r))

    def test_no_fallback(self):
        r = self.base()
        r["cli_fallback"] = False
        self.assertTrue(any("CLI fallback" in x for x in g.validate(r)), g.validate(r))

    def test_no_parity(self):
        r = self.base()
        r["parity_tested"] = False
        self.assertTrue(any("parity" in x for x in g.validate(r)), g.validate(r))

    def test_silent_skew(self):
        r = self.base()
        r["skew_named"] = False
        self.assertTrue(any("version skew" in x for x in g.validate(r)), g.validate(r))

    def test_values_logged(self):
        r = self.base()
        r["secret_values_logged"] = True
        self.assertTrue(
            any("never be logged" in x for x in g.validate(r)), g.validate(r)
        )

    def test_implicit_store(self):
        r = self.base()
        r["store_selection_explicit"] = False
        self.assertTrue(
            any("store selection" in x for x in g.validate(r)), g.validate(r)
        )

    def test_no_rollback(self):
        r = self.base()
        r["rollback_pin"] = ""
        self.assertTrue(any("rollback pin" in x for x in g.validate(r)), g.validate(r))


if __name__ == "__main__":
    unittest.main()
