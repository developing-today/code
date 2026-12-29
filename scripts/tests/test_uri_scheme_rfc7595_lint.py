import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from uri_scheme_rfc7595_lint import (
    audit,
    classify,
    lint_scheme,
    lint_uri,
    validate_scheme,
)


class T(unittest.TestCase):
    def test_example_in_docs_and_tests(self):
        self.assertEqual(lint_uri("example:widget/1", "docs"), [])
        self.assertEqual(lint_uri("example:thing", "test"), [])

    def test_custom_in_docs_must_use_example(self):
        self.assertTrue(lint_uri("myapp://open", "docs"))
        self.assertTrue(lint_uri("myapp://open", "test"))
        self.assertEqual(lint_uri("myapp://open", "test", allowed_custom={"myapp"}), [])

    def test_registered_ok_everywhere(self):
        self.assertEqual(lint_uri("https://example.com/", "docs"), [])
        self.assertEqual(lint_scheme("mailto", "prod"), [])

    def test_example_banned_in_prod(self):
        self.assertTrue(lint_scheme("example", "prod"))

    def test_syntax(self):
        for bad in ("1http", "ht tp", "http:", "", "a"):
            self.assertTrue(validate_scheme(bad), bad)
        self.assertEqual(validate_scheme("coap+tcp"), [])

    def test_x_prefix_discouraged(self):
        self.assertTrue(validate_scheme("x-myapp"))

    def test_uppercase_not_canonical(self):
        self.assertTrue(validate_scheme("HTTP"))
        self.assertEqual(classify("EXAMPLE"), "example")

    def test_prod_custom_needs_allowance(self):
        self.assertTrue(lint_scheme("my-app", "prod"))
        self.assertEqual(lint_scheme("my-app", "prod", allowed_custom={"my-app"}), [])

    def test_near_duplicate_of_registered(self):
        # view.source skeleton-collides with registered view-source
        self.assertTrue(
            lint_scheme("view.source", "prod", allowed_custom={"view.source"})
        )

    def test_audit_corpus_collision(self):
        findings = audit(
            [
                {"scheme": "my-app", "context": "prod"},
                {"scheme": "my.app", "context": "prod"},
            ],
            allowed_custom={"my-app", "my.app"},
        )
        self.assertIn(1, findings)

    def test_lint_uri_no_scheme(self):
        self.assertTrue(lint_uri("/relative/path", "docs"))
        self.assertTrue(lint_uri("noscheme", "docs"))


if __name__ == "__main__":
    unittest.main()
