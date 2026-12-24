import sys, unittest

sys.path.insert(0, "scripts")
from provider_usage_gap_guard import evaluate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(
            evaluate(
                account_checked=True,
                models_surfaced=3,
                catalog_models=3,
                usage_known=True,
                usage_rendered_zero=False,
            ),
            [],
        )

    def test_unchecked(self):
        self.assertTrue(
            any(
                "unchecked" in f
                for f in evaluate(
                    account_checked=False,
                    models_surfaced=0,
                    catalog_models=0,
                    usage_known=False,
                    usage_rendered_zero=False,
                )
            )
        )

    def test_not_surfaced(self):
        self.assertTrue(
            any(
                "not-surfaced" in f
                for f in evaluate(
                    account_checked=True,
                    models_surfaced=0,
                    catalog_models=5,
                    usage_known=True,
                    usage_rendered_zero=False,
                )
            )
        )

    def test_genuinely_empty(self):
        self.assertEqual(
            evaluate(
                account_checked=True,
                models_surfaced=0,
                catalog_models=0,
                usage_known=False,
                usage_rendered_zero=False,
            ),
            [],
        )

    def test_unknown_as_zero(self):
        self.assertTrue(
            any(
                "as-zero" in f
                for f in evaluate(
                    account_checked=True,
                    models_surfaced=1,
                    catalog_models=1,
                    usage_known=False,
                    usage_rendered_zero=True,
                )
            )
        )

    def test_known_zero_ok(self):
        self.assertEqual(
            evaluate(
                account_checked=True,
                models_surfaced=1,
                catalog_models=1,
                usage_known=True,
                usage_rendered_zero=True,
            ),
            [],
        )

    def test_usage_no_catalog(self):
        self.assertTrue(
            any(
                "without-catalog" in f
                for f in evaluate(
                    account_checked=True,
                    models_surfaced=0,
                    catalog_models=0,
                    usage_known=True,
                    usage_rendered_zero=False,
                )
            )
        )

    def test_unchecked_not_empty(self):
        self.assertTrue(
            evaluate(
                account_checked=False,
                models_surfaced=0,
                catalog_models=5,
                usage_known=False,
                usage_rendered_zero=False,
            )
        )


if __name__ == "__main__":
    unittest.main()
