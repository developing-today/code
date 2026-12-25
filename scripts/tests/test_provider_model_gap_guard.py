import sys, unittest

sys.path.insert(0, "scripts")
import provider_model_gap_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_zero_unexplained(self):
        self.assertEqual(
            g.validate({**g.GOOD, "providers": [{"name": "x", "models": []}]}),
            ["provider-zero-models-unexplained"],
        )

    def test_gap_unnamed(self):
        self.assertEqual(
            g.validate(
                {
                    **g.GOOD,
                    "providers": [
                        {
                            "name": "x",
                            "models": [],
                            "empty_reason": "upstream-empty",
                            "config_models": ["m"],
                        }
                    ],
                }
            ),
            ["config-api-model-gap-unnamed"],
        )

    def test_unchecked(self):
        self.assertEqual(
            g.validate({**g.GOOD, "unchecked_providers": ["antigravity"]}),
            ["provider-account-unchecked"],
        )

    def test_no_inventory(self):
        self.assertEqual(
            g.validate({**g.GOOD, "providers": []}), ["provider-inventory-missing"]
        )

    def test_usage_undeclared(self):
        self.assertEqual(
            g.validate({**g.GOOD, "usage_source": "guess"}), ["usage-source-undeclared"]
        )

    def test_no_warning(self):
        self.assertEqual(
            g.validate({**g.GOOD, "warning_on_empty": False}),
            ["empty-provider-warning-missing"],
        )

    def test_row_not_object(self):
        self.assertEqual(
            g.validate({**g.GOOD, "providers": ["x"]}), ["provider-row-not-object"]
        )


if __name__ == "__main__":
    unittest.main()
