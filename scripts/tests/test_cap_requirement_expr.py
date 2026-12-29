import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import cap_requirement_expr as ce  # noqa: E402

EXPR = {
    "all": [
        {"cap": "net.connect"},
        {"any": [{"cap": "fs.read"}, {"cap": "fs.scoped"}]},
        {"optional": {"cap": "fs.cache"}, "name": "cache"},
    ]
}


class CapRequirementExprTest(unittest.TestCase):
    def test_satisfied_with_optional_absent_is_clean_skip(self):
        out = ce.evaluate(EXPR, {"net.connect", "fs.scoped"})
        self.assertTrue(out.satisfied)
        self.assertFalse(ce.optional_granted(out, "cache"))
        self.assertEqual(out.missing_required, frozenset())
        self.assertEqual(out.denied_wants, ())

    def test_optional_granted(self):
        out = ce.evaluate(EXPR, {"net.connect", "fs.read", "fs.cache"})
        self.assertTrue(ce.optional_granted(out, "cache"))

    def test_missing_required_named(self):
        out = ce.evaluate(EXPR, {"fs.read"})
        self.assertFalse(out.satisfied)
        self.assertEqual(out.missing_required, frozenset({"net.connect"}))
        self.assertEqual(out.denied_wants, ("net.connect",))

    def test_any_alternative_discharges_misses(self):
        out = ce.evaluate(EXPR, {"net.connect", "fs.read"})
        self.assertTrue(out.satisfied)
        self.assertEqual(out.missing_required, frozenset())

    def test_unknown_optional_name_raises(self):
        out = ce.evaluate(EXPR, {"net.connect", "fs.read"})
        with self.assertRaises(ce.CapExprError):
            ce.optional_granted(out, "cach")

    def test_malformed_expressions_rejected(self):
        for bad in (
            {},
            {"cap": "NoDots"},
            {"all": []},
            {"optional": {"cap": "fs.cache"}},
            {"cap": "fs.read", "any": []},
            {"bogus": 1},
        ):
            with self.assertRaises(ce.CapExprError):
                ce.evaluate(bad, set())

    def test_cap_state_event_deterministic(self):
        a = ce.cap_state_event(ce.evaluate(EXPR, {"fs.scoped", "net.connect"}))
        b = ce.cap_state_event(ce.evaluate(EXPR, {"net.connect", "fs.scoped"}))
        self.assertEqual(a, b)
        self.assertEqual(a["participant"], 0)
        self.assertEqual(a["type"], "cap_state")
        self.assertEqual(a["granted"], ["fs.scoped", "net.connect"])
        self.assertEqual(a["optional"], {"cache": False})
        self.assertEqual(len(a["digest"]), 64)


if __name__ == "__main__":
    unittest.main()
