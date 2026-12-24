import importlib.util
import pathlib
import sys
import unittest

_PATH = pathlib.Path(__file__).resolve().parents[1] / "rfc9156_qname_minimisation.py"
_spec = importlib.util.spec_from_file_location("rfc9156_qname_minimisation", _PATH)
mod = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = mod
_spec.loader.exec_module(mod)


class PlanTests(unittest.TestCase):
    def test_one_label_at_a_time_with_a_qtype(self):
        plan = mod.plan_queries("www.example.com", "MX")
        self.assertEqual(
            [(q.name, q.qtype, q.final) for q in plan],
            [
                ("com.", "A", False),
                ("example.com.", "A", False),
                ("www.example.com.", "MX", True),
            ],
        )

    def test_aaaa_final_uses_aaaa_intermediates(self):
        plan = mod.plan_queries("a.b.example", "AAAA")
        self.assertTrue(all(q.qtype == "AAAA" for q in plan))

    def test_meta_qtypes_never_minimised(self):
        for qtype in ("DS", "NSEC", "ANY", "AXFR"):
            plan = mod.plan_queries("www.example.com", qtype)
            self.assertEqual(len(plan), 1, qtype)
            self.assertTrue(plan[0].final)
            self.assertEqual(plan[0].qtype, qtype)
        # And no intermediate query in a normal plan carries a meta type.
        plan = mod.plan_queries("a.b.c.d.example", "TXT")
        self.assertTrue(
            all(q.qtype not in mod.META_QTYPES for q in plan if not q.final)
        )

    def test_known_zone_cut_is_starting_point(self):
        plan = mod.plan_queries(
            "www.example.com", "A", known_zone_cuts=("example.com", "com")
        )
        self.assertEqual([q.name for q in plan], ["www.example.com."])
        plan = mod.plan_queries(
            "a.b.example.com", "A", known_zone_cuts=("example.com",)
        )
        self.assertEqual(
            [q.name for q in plan], ["b.example.com.", "a.b.example.com."]
        )

    def test_deep_label_iteration_cap_is_explicit(self):
        self.assertEqual(mod.MAX_MINIMISATION_ITERATIONS, 10)
        deep = ".".join(f"l{i}" for i in range(30)) + ".example"
        plan = mod.plan_queries(deep, "A")
        intermediates = [q for q in plan if not q.final]
        self.assertEqual(len(intermediates), mod.MAX_MINIMISATION_ITERATIONS)
        # Cap collapses leftmost labels into the first query.
        self.assertGreater(len(intermediates[0].name.split(".")), 3)
        self.assertTrue(plan[-1].final)

    def test_invalid_inputs_rejected(self):
        for name, qtype in (("", "A"), ("a..b", "A"), ("x" * 64, "A"),
                            ("example.com", "BOGUS")):
            with self.assertRaises(mod.MinimisationError, msg=(name, qtype)):
                mod.plan_queries(name, qtype)


class ResponseTests(unittest.TestCase):
    def test_relaxed_nxdomain_continues_strict_stops(self):
        plan = mod.plan_queries("www.example.com", "A")
        self.assertEqual(mod.next_after_response(plan, 0, "NXDOMAIN"), plan[1])
        self.assertIsNone(
            mod.next_after_response(plan, 0, "NXDOMAIN", strict=True)
        )
        self.assertEqual(mod.next_after_response(plan, 0, "NOERROR"), plan[1])
        self.assertIsNone(mod.next_after_response(plan, len(plan) - 1, "NOERROR"))


if __name__ == "__main__":
    unittest.main()
