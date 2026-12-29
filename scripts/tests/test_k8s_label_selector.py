"""Kubernetes LabelSelector tests (#27446)."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "k8s_label_selector.py"
spec = importlib.util.spec_from_file_location("k8s_label_selector", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class LabelSelectorTest(unittest.TestCase):
    def test_null_matches_nothing_empty_matches_all(self):
        self.assertFalse(mod.matches(None, {"app": "web"}))
        self.assertFalse(mod.matches(None, {}))
        self.assertTrue(mod.matches({}, {}))
        self.assertTrue(mod.matches({}, {"app": "web"}))
        self.assertEqual(mod.validate_selector(None), [])
        self.assertEqual(mod.validate_selector({}), [])

    def test_63_char_bounds(self):
        self.assertEqual(mod.validate_label_key("a" * 63), [])
        self.assertTrue(mod.validate_label_key("a" * 64))
        self.assertEqual(mod.validate_label_value("v" * 63), [])
        self.assertTrue(mod.validate_label_value("v" * 64))
        self.assertEqual(mod.validate_label_value(""), [])
        self.assertTrue(mod.validate_label_value("-leading"))
        self.assertTrue(mod.validate_label_value("trailing-"))
        self.assertEqual(mod.validate_label_key("example.com/" + "a" * 63), [])
        self.assertTrue(mod.validate_label_key("example.com/" + "a" * 64))
        self.assertTrue(mod.validate_label_key("-bad"))
        self.assertTrue(mod.validate_label_key("a/b/c"))
        self.assertTrue(mod.validate_label_key("kubernetes.io/name"))

    def test_match_labels_and_expressions_conjunction(self):
        selector = {
            "matchLabels": {"app": "web"},
            "matchExpressions": [
                {"key": "tier", "operator": "In", "values": ["frontend", "edge"]},
                {"key": "debug", "operator": "DoesNotExist"},
            ],
        }
        self.assertTrue(mod.matches(selector, {"app": "web", "tier": "edge"}))
        self.assertFalse(mod.matches(selector, {"app": "web", "tier": "backend"}))
        self.assertFalse(mod.matches(selector, {"app": "api", "tier": "edge"}))
        self.assertFalse(
            mod.matches(selector, {"app": "web", "tier": "edge", "debug": "1"})
        )

    def test_operators(self):
        labels = {"app": "web", "tier": "frontend"}
        self.assertTrue(
            mod.matches(
                {"matchExpressions": [{"key": "app", "operator": "Exists"}]}, labels
            )
        )
        self.assertFalse(
            mod.matches(
                {"matchExpressions": [{"key": "missing", "operator": "Exists"}]}, labels
            )
        )
        self.assertTrue(
            mod.matches(
                {
                    "matchExpressions": [
                        {"key": "tier", "operator": "NotIn", "values": ["backend"]}
                    ]
                },
                labels,
            )
        )
        # NotIn also matches objects lacking the key entirely.
        self.assertTrue(
            mod.matches(
                {
                    "matchExpressions": [
                        {"key": "missing", "operator": "NotIn", "values": ["x"]}
                    ]
                },
                labels,
            )
        )

    def test_expression_validation(self):
        bad = [
            {"matchExpressions": [{"key": "a", "operator": "In", "values": []}]},
            {"matchExpressions": [{"key": "a", "operator": "Exists", "values": ["x"]}]},
            {"matchExpressions": [{"key": "a", "operator": "Bogus", "values": ["x"]}]},
            {
                "matchExpressions": [
                    {"key": "a", "operator": "In", "values": ["x", "x"]}
                ]
            },
            {"matchLabels": {"a" * 64: "v"}},
            {"unknownField": {}},
        ]
        for selector in bad:
            self.assertTrue(mod.validate_selector(selector), selector)
            with self.assertRaises(ValueError):
                mod.matches(selector, {})


if __name__ == "__main__":
    unittest.main()
