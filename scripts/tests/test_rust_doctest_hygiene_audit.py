import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from rust_doctest_hygiene_audit import audit_text, parse_fence_info


def doc(*lines):
    return "\n".join("/// " + line for line in lines) + "\n"


class DoctestHygieneTests(unittest.TestCase):
    def test_bare_ignore_is_violation(self):
        records = audit_text(doc("```ignore", "let x = 1;", "```"))
        self.assertEqual(len(records), 1)
        self.assertTrue(records[0]["violations"])

    def test_rust_ignore_attr_is_violation(self):
        records = audit_text(doc("```rust,ignore", "let x = 1;", "```"))
        self.assertTrue(records[0]["violations"])

    def test_no_run_and_compile_fail_clean(self):
        for fence in ("```no_run", "```compile_fail", "```rust"):
            records = audit_text(doc(fence, "let x = 1;", "```"))
            self.assertEqual(records[0]["violations"], [], fence)

    def test_text_fence_clean(self):
        records = audit_text(doc("```text", "ignore this", "```"))
        self.assertEqual(records[0]["violations"], [])

    def test_global_state_without_standalone_flagged(self):
        records = audit_text(
            doc("```rust", 'std::env::set_var("K", "V");', "```")
        )
        self.assertTrue(records[0]["violations"])

    def test_global_state_with_standalone_clean(self):
        records = audit_text(
            doc(
                "```rust,standalone_crate",
                'std::env::set_var("K", "V");',
                "```",
            )
        )
        self.assertEqual(records[0]["violations"], [])

    def test_parse_fence_info(self):
        language, attrs = parse_fence_info("rust,standalone_crate")
        self.assertEqual(language, "rust")
        self.assertEqual(attrs, {"standalone_crate"})


if __name__ == "__main__":
    unittest.main()
