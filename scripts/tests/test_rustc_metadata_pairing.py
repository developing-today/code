"""Reproducible-build metadata pairing tests (#27480)."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rustc_metadata_pairing.py"
spec = importlib.util.spec_from_file_location("rustc_metadata_pairing", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


def invocation(crate, metadata, extra):
    return [
        "rustc",
        "--crate-name",
        crate,
        "-C",
        "metadata=" + metadata,
        "-C",
        "extra-filename=" + extra,
    ]


class InvocationTest(unittest.TestCase):
    def test_paired_flags_pass(self):
        self.assertEqual(
            mod.check_invocation(invocation("serde", "abc123", "-abc123")), []
        )

    def test_joined_flag_form_parsed(self):
        argv = ["rustc", "-Cmetadata=abc", "-Cextra-filename=-abc"]
        self.assertEqual(mod.check_invocation(argv), [])

    def test_metadata_without_extra_flagged(self):
        errors = mod.check_invocation(["rustc", "-C", "metadata=abc"])
        self.assertEqual(len(errors), 1)
        self.assertIn("paired", errors[0])

    def test_extra_without_metadata_flagged(self):
        errors = mod.check_invocation(["rustc", "-C", "extra-filename=-abc"])
        self.assertEqual(len(errors), 1)

    def test_extra_must_carry_metadata(self):
        errors = mod.check_invocation(invocation("serde", "abc", "-xyz"))
        self.assertEqual(len(errors), 1)
        self.assertIn("collide", errors[0])

    def test_neither_flag_ok(self):
        self.assertEqual(mod.check_invocation(["rustc", "main.rs"]), [])


class GraphTest(unittest.TestCase):
    def test_diamond_distinct_metadata_distinct_extra(self):
        graph = [invocation("serde", "aaa", "-aaa"), invocation("serde", "bbb", "-bbb")]
        self.assertEqual(mod.check_graph(graph), [])

    def test_diamond_collision_flagged(self):
        graph = [
            invocation("serde", "aaa", "-same-aaa"),
            invocation("serde", "bbb", "-same-aaa"),
        ]
        errors = mod.check_graph(graph)
        self.assertTrue(any("collision" in e or "carry" in e for e in errors))

    def test_same_metadata_two_extras_flagged(self):
        graph = [
            invocation("serde", "aaa", "-aaa"),
            invocation("serde", "aaa", "-x-aaa"),
        ]
        errors = mod.check_graph(graph)
        self.assertTrue(any("two extra-filenames" in e for e in errors))


class DeterministicHashTest(unittest.TestCase):
    def test_order_insensitive_and_repeatable(self):
        a = mod.deterministic_metadata_hash(
            {"crate": "serde", "features": ["std", "derive"]}
        )
        b = mod.deterministic_metadata_hash(
            {"features": ["std", "derive"], "crate": "serde"}
        )
        self.assertEqual(a, b)
        self.assertEqual(
            a,
            mod.deterministic_metadata_hash(
                {"crate": "serde", "features": ["std", "derive"]}
            ),
        )

    def test_input_change_changes_hash(self):
        a = mod.deterministic_metadata_hash({"crate": "serde"})
        b = mod.deterministic_metadata_hash({"crate": "serde2"})
        self.assertNotEqual(a, b)


if __name__ == "__main__":
    unittest.main()
