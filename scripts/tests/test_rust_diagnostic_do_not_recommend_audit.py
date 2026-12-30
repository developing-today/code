import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rust_diagnostic_do_not_recommend_audit import audit_source, main


class T(unittest.TestCase):
    def test_blanket_missing_flagged(self):
        f = audit_source("impl<T> From<T> for Wrapper<T> {}")
        self.assertEqual([x["code"] for x in f], ["blanket-impl-recommended"])

    def test_blanket_with_attr_clean(self):
        self.assertEqual(
            audit_source(
                "#[diagnostic::do_not_recommend]\nimpl<T> From<T> for Wrapper<T> {}"
            ),
            [],
        )

    def test_concrete_with_attr_flagged(self):
        f = audit_source(
            "#[diagnostic::do_not_recommend]\nimpl From<u8> for Wrapper {}"
        )
        self.assertEqual(f[0]["code"], "do-not-recommend-on-concrete")

    def test_concrete_plain_clean(self):
        self.assertEqual(audit_source("impl From<u8> for Wrapper {}"), [])

    def test_expect_without_reason(self):
        f = audit_source("#[expect(dead_code)]\nfn f() {}")
        self.assertEqual(f[0]["code"], "expect-without-reason")

    def test_unfulfilled_allowed_flagged(self):
        f = audit_source("#![allow(unfulfilled_lint_expectations)]")
        self.assertEqual(f[0]["code"], "unfulfilled-expectations-allowed")

    def test_main_clean(self):
        self.assertEqual(main(), 0)


if __name__ == "__main__":
    unittest.main()
