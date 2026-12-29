import sys, unittest

sys.path.insert(0, "scripts")
import bidi_control_override_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_missing(self):
        self.assertEqual(g.validate({}), ["text-missing"])

    def test_override(self):
        self.assertEqual(
            g.validate({"text": "a" + chr(0x202E) + "b"}), ["bidi-control-unescaped"]
        )

    def test_override_code(self):
        self.assertEqual(
            g.validate(
                {
                    "text": "a" + chr(0x202E) + "b",
                    "context": "code",
                    "controls_escaped": True,
                }
            ),
            ["bidi-control-in-code-not-rejected"],
        )

    def test_not_isolated(self):
        self.assertEqual(
            g.validate({"text": "x", "user_text": True}), ["user-text-not-isolated"]
        )

    def test_bad_dir(self):
        self.assertEqual(g.validate({"text": "x", "dir": "sideways"}), ["dir-invalid"])

    def test_no_lang(self):
        self.assertEqual(g.validate({"text": "x", "document": True}), ["lang-missing"])

    def test_contrast(self):
        self.assertEqual(
            g.validate({"text": "x", "contrast_ratio": 3.0}), ["contrast-below-aa"]
        )


if __name__ == "__main__":
    unittest.main()
