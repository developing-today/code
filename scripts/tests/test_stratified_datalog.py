import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import stratified_datalog as dl  # noqa: E402

A = dl.Atom
R = dl.Rule
REACH = [
    R(A("reach", ("?x", "?y")), (A("edge", ("?x", "?y")),)),
    R(A("reach", ("?x", "?z")), (A("edge", ("?x", "?y")), A("reach", ("?y", "?z")))),
]


class StratifiedDatalogTest(unittest.TestCase):
    def test_transitive_closure(self):
        rel, stats = dl.evaluate({"edge": {("a", "b"), ("b", "c"), ("c", "d")}}, REACH)
        self.assertEqual(
            rel["reach"],
            frozenset(
                {("a", "b"), ("b", "c"), ("c", "d"), ("a", "c"), ("b", "d"), ("a", "d")}
            ),
        )
        self.assertEqual(stats["derived_tuples"], 6)

    def test_negation_over_lower_stratum(self):
        rules = REACH + [
            R(
                A("unreached", ("?x",)),
                (A("node", ("?x",)), A("reach", ("a", "?x"), negated=True)),
            )
        ]
        rel, stats = dl.evaluate(
            {"edge": {("a", "b")}, "node": {("a",), ("b",), ("z",)}}, rules
        )
        self.assertEqual(rel["unreached"], frozenset({("a",), ("z",)}))
        self.assertEqual(stats["strata"], 2)

    def test_unstratified_negation_cycle_rejected(self):
        rules = [
            R(A("p", ("?x",)), (A("node", ("?x",)), A("q", ("?x",), True))),
            R(A("q", ("?x",)), (A("node", ("?x",)), A("p", ("?x",), True))),
        ]
        with self.assertRaises(dl.DatalogError):
            dl.evaluate({"node": {("a",)}}, rules)

    def test_unsafe_variables_rejected(self):
        with self.assertRaises(dl.DatalogError):
            dl.evaluate(
                {"edge": {("a", "b")}}, [R(A("p", ("?y",)), (A("edge", ("?x", "?x")),))]
            )
        with self.assertRaises(dl.DatalogError):
            dl.evaluate(
                {"edge": {("a", "b")}},
                [
                    R(
                        A("p", ("?x",)),
                        (A("edge", ("?x", "?x")), A("edge", ("?y", "?x"), True)),
                    )
                ],
            )

    def test_caps_refuse_instead_of_truncating(self):
        base = {"edge": {("a", "b"), ("b", "c"), ("c", "d")}}
        with self.assertRaises(dl.DatalogCapExceeded) as ctx:
            dl.evaluate(base, REACH, dl.Caps(max_derived_tuples=3))
        self.assertEqual(ctx.exception.cap, "max_derived_tuples")
        with self.assertRaises(dl.DatalogCapExceeded):
            dl.evaluate(base, REACH, dl.Caps(max_hops=1))
        with self.assertRaises(dl.DatalogCapExceeded):
            dl.evaluate(base, REACH, dl.Caps(max_steps=2))

    def test_join_and_constants(self):
        rules = [
            R(
                A("grandparent", ("?x", "?z")),
                (A("parent", ("?x", "?y")), A("parent", ("?y", "?z"))),
            ),
            R(A("has_child_ann", ("?x",)), (A("parent", ("?x", "ann")),)),
        ]
        rel, _ = dl.evaluate(
            {"parent": {("bo", "cy"), ("cy", "ann"), ("cy", "di")}}, rules
        )
        self.assertEqual(rel["grandparent"], frozenset({("bo", "ann"), ("bo", "di")}))
        self.assertEqual(rel["has_child_ann"], frozenset({("cy",)}))

    def test_arity_mismatch_rejected(self):
        with self.assertRaises(dl.DatalogError):
            dl.evaluate(
                {"edge": {("a", "b")}}, [R(A("p", ("?x",)), (A("edge", ("?x",)),))]
            )


if __name__ == "__main__":
    unittest.main()
