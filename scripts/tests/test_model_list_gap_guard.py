import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from model_list_gap_guard import evaluate  # noqa: E402

OK = {
    "providers": [{"name": "a", "models": 3}, {"name": "b", "models": 2}],
    "config_catalog_models": 5,
    "picker_models": 5,
    "account_checked": True,
}


class TestModelListGapGuard(unittest.TestCase):
    def test_healthy(self):
        self.assertEqual(evaluate(OK), [])

    def test_not_surfaced(self):
        state = {
            **OK,
            "providers": [{"name": "a", "models": 0}] * 13,
            "picker_models": 0,
        }
        self.assertEqual(evaluate(state), ["provider-models-not-surfaced"])

    def test_genuinely_empty_catalog_distinct(self):
        state = {
            **OK,
            "providers": [{"name": "a", "models": 0}],
            "config_catalog_models": 0,
            "picker_models": 0,
        }
        self.assertEqual(evaluate(state), ["no-models-configured"])

    def test_picker_not_listing(self):
        self.assertIn(
            "picker-not-listing-surfaced-models", evaluate({**OK, "picker_models": 0})
        )

    def test_account_unchecked(self):
        self.assertIn(
            "account-access-unchecked", evaluate({**OK, "account_checked": None})
        )
        self.assertIn(
            "account-access-unchecked", evaluate({**OK, "account_checked": False})
        )

    def test_malformed_provider_count(self):
        state = {**OK, "providers": [{"name": "a", "models": -1}]}
        self.assertIn("malformed-provider-model-count", evaluate(state))

    def test_malformed_catalog(self):
        self.assertIn(
            "malformed-catalog-count", evaluate({**OK, "config_catalog_models": "many"})
        )

    def test_partial_surfacing_ok(self):
        state = {
            **OK,
            "providers": [{"name": "a", "models": 0}, {"name": "b", "models": 2}],
            "picker_models": 2,
        }
        self.assertEqual(evaluate(state), [])


if __name__ == "__main__":
    unittest.main()
