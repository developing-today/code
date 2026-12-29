import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from pg_overexplain_options import (  # noqa: E402
    OPTIONS,
    WORKED_EXAMPLE,
    check_version,
    guidance,
    validate_example,
)


class OptionsTest(unittest.TestCase):
    def test_options_documented(self):
        self.assertEqual(set(OPTIONS), {"DEBUG", "RANGE_TABLE"})
        self.assertIn("Disabled Nodes", OPTIONS["DEBUG"]["adds"])
        self.assertIn("Range Table", OPTIONS["RANGE_TABLE"]["adds"])

    def test_safe_context_allowed(self):
        allowed, _ = guidance("DEBUG", "interactive session on replica")
        self.assertTrue(allowed)

    def test_preload_refused(self):
        allowed, reasons = guidance(
            "RANGE_TABLE", "shared_preload_libraries on primary"
        )
        self.assertFalse(allowed)
        self.assertTrue(any("unsafe" in r for r in reasons))

    def test_untrusted_sql_refused(self):
        allowed, _ = guidance("DEBUG", "interactive session, untrusted SQL")
        self.assertFalse(allowed)

    def test_unknown_context_and_option_refused(self):
        self.assertFalse(guidance("DEBUG", "somewhere")[0])
        self.assertFalse(guidance("ANALYZE", "interactive session")[0])

    def test_worked_example_valid(self):
        self.assertTrue(validate_example("DEBUG", WORKED_EXAMPLE["plan"])["valid"])
        self.assertIn("interpretation", WORKED_EXAMPLE)

    def test_missing_section_and_old_version(self):
        result = validate_example("DEBUG", "Seq Scan on t")
        self.assertFalse(result["valid"])
        self.assertEqual(len(result["findings"]), 4)
        self.assertFalse(check_version(17)["valid"])
        self.assertTrue(check_version(18)["valid"])


if __name__ == "__main__":
    unittest.main()
