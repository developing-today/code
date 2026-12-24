import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rust_expect_lint_audit import audit_source, convertible_site

S = '#![allow(dead_code)]\n#[allow(clippy::all)]\nfn f() {}\n#[expect(unused, reason = "x")]\nfn g() {}\n#[expect(dead_code)]\nfn h() {}\n'


class T(unittest.TestCase):
    def test_counts(self):
        a = audit_source(S)
        self.assertEqual(a["allow_crate"], ["dead_code"])
        self.assertEqual(a["convertible"], ["clippy::all"])
        self.assertEqual(a["expect_without_reason"], ["dead_code"])

    def test_ratio(self):
        self.assertAlmostEqual(audit_source(S)["adoption_ratio"], 0.5)

    def test_convert(self):
        self.assertIn(
            "#[expect(clippy::all, reason =",
            convertible_site("    #[allow(clippy::all)]"),
        )

    def test_convert_rejects_crate(self):
        with self.assertRaises(ValueError):
            convertible_site("#![allow(dead_code)]")

    def test_allow_with_reason_not_convertible(self):
        a = audit_source('#[allow(unused, reason = "kept")]\nfn f(){}')
        self.assertEqual(a["convertible"], [])
        self.assertEqual(a["allow_with_reason"], ["unused"])

    def test_empty(self):
        self.assertEqual(audit_source("fn main(){}")["convertible"], [])


if __name__ == "__main__":
    unittest.main()
