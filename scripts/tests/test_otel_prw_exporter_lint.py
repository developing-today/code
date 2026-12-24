import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from otel_prw_exporter_lint import validate_config


class PrwExporterLintTest(unittest.TestCase):
    def test_clean_config_passes(self):
        errors, warnings = validate_config(
            {
                "include_metadata_keys": ["X-Scope-OrgID"],
                "translation_strategy": "UnderscoreEscapingWithSuffixes",
            }
        )
        self.assertEqual([], errors)
        self.assertEqual([], warnings)

    def test_reserved_headers_rejected_case_insensitively(self):
        for key in (
            "Content-Type",
            "x-prometheus-remote-write-version",
            "Authorization",
        ):
            errors, _ = validate_config({"include_metadata_keys": [key]})
            self.assertEqual(1, len(errors), key)

    def test_duplicate_metadata_keys_rejected(self):
        errors, _ = validate_config({"include_metadata_keys": ["X-Tenant", "x-tenant"]})
        self.assertTrue(errors)

    def test_wal_drops_metadata_keys_warns(self):
        errors, warnings = validate_config(
            {
                "include_metadata_keys": ["X-Scope-OrgID"],
                "sending_queue": {"storage": {"directory": "/var/lib/otel/wal"}},
            }
        )
        self.assertEqual([], errors)
        self.assertEqual(1, len(warnings))
        self.assertIn("dropped on WAL replay", warnings[0])

    def test_wal_without_directory_is_error(self):
        errors, _ = validate_config({"wal": {"enabled": True}})
        self.assertTrue(errors)

    def test_unknown_strategy_and_suffix_contradiction(self):
        errors, _ = validate_config({"translation_strategy": "EscapeEverything"})
        self.assertTrue(errors)
        errors, _ = validate_config(
            {
                "translation_strategy": "UnderscoreEscapingWithSuffixes",
                "add_metric_suffixes": False,
            }
        )
        self.assertTrue(errors)

    def test_constant_labels_precedence_warning(self):
        errors, warnings = validate_config(
            {
                "translation_strategy": "NoTranslation",
                "resource_constant_labels": {"deployment.environment": "prod"},
            }
        )
        self.assertEqual([], errors)
        self.assertEqual(1, len(warnings))
        self.assertIn("precedence", warnings[0])


if __name__ == "__main__":
    unittest.main()
