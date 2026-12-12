"""Regression tests for capability-catalogue snapshot validation."""

import csv
import runpy
import tempfile
import unittest
from pathlib import Path

validator = runpy.run_path(str(Path(__file__).with_name("check_capability_catalogue.py")))
validate_catalogue = validator["validate_catalogue"]


class CatalogueTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.path = Path(self.temp.name) / "catalogue.csv"
        self.header = sorted(validator["REQUIRED_COLUMNS"])
        self.entry = dict.fromkeys(self.header, "explicitly unverified")
        self.entry.update(dict.fromkeys(validator["SOURCES"], "https://example.com/evidence"))
        self.entry.update(name="test.provider", kind="Request")

    def write(self, *rows):
        with self.path.open("w", encoding="utf-8", newline="") as stream:
            writer = csv.DictWriter(stream, fieldnames=self.header)
            writer.writeheader()
            writer.writerows(rows)

    def test_checked_in_snapshot(self):
        self.assertGreater(validate_catalogue(validator["DEFAULT_CATALOGUE"]), 0)

    def test_explicit_unverified_dispositions_are_valid(self):
        self.write(self.entry)
        self.assertEqual(validate_catalogue(self.path), 1)

    def test_duplicate_provider_fails(self):
        self.write(self.entry, self.entry)
        with self.assertRaisesRegex(ValueError, "duplicate provider test.provider"):
            validate_catalogue(self.path)

    def test_unknown_kind_fails(self):
        self.write(self.entry | {"kind": "Unclassified"})
        with self.assertRaisesRegex(ValueError, "unknown kind"):
            validate_catalogue(self.path)

    def test_missing_source_url_fails(self):
        self.write(self.entry | {"signature_url": ""})
        with self.assertRaisesRegex(ValueError, "signature_url needs a source URL"):
            validate_catalogue(self.path)

    def test_string_path_is_accepted_and_non_path_fails_closed(self):
        self.write(self.entry)
        self.assertEqual(validate_catalogue(str(self.path)), 1)
        with self.assertRaisesRegex(ValueError, "catalogue path must be a filesystem path"):
            validate_catalogue(123)

    def test_empty_and_surrogate_paths_fail_closed(self):
        # Boundary (#23542): empty/surrogate/NUL paths raise ValueError,
        # never leak IsADirectoryError or UnicodeEncodeError from open.
        for bad in ("", "bad\ud800.csv", "a\x00b", b"/tmp/x.csv"):
            with self.subTest(bad=repr(bad)):
                with self.assertRaisesRegex(ValueError, "catalogue path must be"):
                    validate_catalogue(bad)

    def test_whitespace_and_credential_source_urls_fail(self):
        for url in (
            "https://exa mple.com/evidence",
            "https://example.com/ev\tidence",
            "https://user:secret@example.com/evidence",
            "https://@example.com/evidence",
            "https://example.com:99999/evidence",
        ):
            with self.subTest(url=url):
                self.write(self.entry | {"registry_url": url})
                with self.assertRaisesRegex(ValueError, "registry_url needs a source URL"):
                    validate_catalogue(self.path)

    def test_blank_target_disposition_fails(self):
        self.write(self.entry | {"web": " "})
        with self.assertRaisesRegex(ValueError, "web needs an explicit disposition"):
            validate_catalogue(self.path)


if __name__ == "__main__":
    unittest.main()
