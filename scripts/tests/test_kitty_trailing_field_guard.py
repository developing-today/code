import sys, unittest

sys.path.insert(0, "scripts")
import kitty_trailing_field_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_key_trailing(self):
        self.assertEqual(
            g.validate({**g.GOOD, "key_components": 4}),
            ["key-field-trailing-components-accepted"],
        )

    def test_mod_trailing(self):
        self.assertEqual(
            g.validate({**g.GOOD, "modifier_components": 3}),
            ["modifier-field-trailing-components-accepted"],
        )

    def test_key_missing(self):
        self.assertEqual(
            g.validate({k: v for k, v in g.GOOD.items() if k != "key_components"}),
            ["key-components-missing"],
        )

    def test_semicolon(self):
        self.assertEqual(
            g.validate({**g.GOOD, "extra_semicolon_fields": "ignore"}),
            ["extra-semicolon-fields-not-rejected"],
        )

    def test_fail_open(self):
        self.assertEqual(
            g.validate({**g.GOOD, "malformed_result": "ordinary-event"}),
            ["malformed-frame-not-fail-closed"],
        )

    def test_alt_undeclared(self):
        self.assertEqual(
            g.validate({**g.GOOD, "alternate_key_forms": "none"}),
            ["valid-alternate-key-forms-undeclared"],
        )

    def test_no_regression(self):
        self.assertEqual(
            g.validate({**g.GOOD, "regression_frames": False}),
            ["trailing-field-regression-frames-missing"],
        )


if __name__ == "__main__":
    unittest.main()
