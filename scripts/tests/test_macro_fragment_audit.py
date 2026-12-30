import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from macro_fragment_audit import audit_source


class MacroFragmentAudit(unittest.TestCase):
    def rules(self, src, edition=2021):
        return {f["rule"] for f in audit_source(src, edition=edition)}

    def test_pat_top_alternation_warns(self):
        self.assertIn(
            "pat-top-alternation",
            self.rules("macro_rules! m { ($p:pat | $q:pat) => {} }"),
        )

    def test_pat_param_avoids_alternation_warning(self):
        self.assertNotIn(
            "pat-top-alternation",
            self.rules("macro_rules! m { ($p:pat_param | $q:pat_param) => {} }"),
        )

    def test_pat_param_needs_2021(self):
        self.assertIn(
            "edition-availability",
            self.rules("macro_rules! m { ($p:pat_param) => {} }", 2018),
        )

    def test_expr_2021_needs_2024(self):
        self.assertIn(
            "edition-availability",
            self.rules("macro_rules! m { ($e:expr_2021) => {} }", 2021),
        )

    def test_expr_follow_set_rejects_pipe(self):
        self.assertIn(
            "follow-set", self.rules("macro_rules! m { ($e:expr | $f:expr) => {} }")
        )

    def test_expr_follow_set_allows_comma_and_semicolon(self):
        self.assertEqual(
            audit_source("macro_rules! m { ($e:expr, $f:expr; ) => {} }", 2021), []
        )

    def test_unknown_specifier(self):
        self.assertIn(
            "unknown-specifier", self.rules("macro_rules! m { ($x:bogus) => {} }")
        )

    def test_expr_in_2024_warns_about_let(self):
        self.assertIn(
            "expr-let-exclusion", self.rules("macro_rules! m { ($e:expr) => {} }", 2024)
        )


if __name__ == "__main__":
    unittest.main()
