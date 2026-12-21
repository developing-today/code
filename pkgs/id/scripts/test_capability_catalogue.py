"""Regression tests for capability-catalogue snapshot validation."""

import csv
import json
import os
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

    def write_history_for_drift(self, *names):
        self.header.extend([
            "version", "side", "required_actor_scope", "default_ceiling", "disclosure_class"
        ])
        metadata = dict(
            version="1", side="Host", required_actor_scope="ChatRead",
            default_ceiling="Excluded", disclosure_class="cap.none",
        )
        self.write(*(self.entry | metadata | {"name": name} for name in names))

    def write_registry(self, *rows):
        path = self.path.with_name("registry.json")
        path.write_text(json.dumps({"format": validator["REGISTRY_FORMAT"], "providers": rows}),
                        encoding="utf-8")
        return path

    @staticmethod
    def registry_row(name, version=1):
        return dict(
            name=name, version=version, kind="request", side="host",
            required_scope="chat_read", default_ceiling="excluded",
            **{"class": "cap.none"},
        )

    def test_registry_drift_reports_structure_without_support_evidence(self):
        self.write_history_for_drift("test.provider", "other.provider", "gone.provider")
        registry = self.write_registry(
            self.registry_row("other.provider"), self.registry_row("test.provider", 2),
            self.registry_row("fresh.provider"),
        )
        before = self.path.read_bytes()
        result = validator["compare_registry"](self.path, registry)
        self.assertEqual(result, {
            "format": "id.provider-catalogue.summary-drift.v1",
            "historical_count": 3, "registry_count": 3, "added": ["fresh.provider"],
            "removed": ["gone.provider"], "shared_order_changed": True,
            "changed_summary_fields": {"test.provider": {"version": {"historical": 1, "current": 2}}},
        })
        self.assertEqual(self.path.read_bytes(), before)

    def test_registry_drift_ignores_position_shifts_from_provider_churn(self):
        self.write_history_for_drift("first.provider", "retired.provider", "last.provider")
        registry = self.write_registry(
            self.registry_row("new.provider"), self.registry_row("first.provider"),
            self.registry_row("last.provider"),
        )
        result = validator["compare_registry"](self.path, registry)
        self.assertEqual(result["added"], ["new.provider"])
        self.assertEqual(result["removed"], ["retired.provider"])
        self.assertEqual(result["changed_summary_fields"], {})
        self.assertFalse(result["shared_order_changed"])

    def test_registry_drift_refuses_duplicates_and_unknown_kinds(self):
        self.write_history_for_drift("test.provider")
        row = self.registry_row("test.provider")
        with self.assertRaisesRegex(ValueError, "duplicate registry provider"):
            validator["compare_registry"](self.path, self.write_registry(row, row))
        with self.assertRaisesRegex(ValueError, "invalid registry kind"):
            validator["compare_registry"](self.path, self.write_registry(row | {"kind": "mystery"}))

    def test_registry_drift_rejects_blank_classifications(self):
        self.write_history_for_drift("test.provider")
        original = self.path.read_bytes()
        row = self.registry_row("test.provider")
        for classification in ("", " \t\n", "\u00a0", None):
            with self.subTest(classification=classification):
                registry = self.write_registry(row | {"class": classification})
                with self.assertRaisesRegex(ValueError, "missing registry class for test[.]provider"):
                    validator["compare_registry"](self.path, registry)
                self.assertEqual(self.path.read_bytes(), original)
        valid = self.write_registry(row)
        self.assertEqual(validator["compare_registry"](self.path, valid)["registry_count"], 1)

    def test_registry_drift_refuses_case_variant_duplicates(self):
        self.write_history_for_drift("test.provider")
        lower = self.registry_row("test.provider")
        upper = self.registry_row("TEST.Provider")
        for first, second in ((lower, upper), (upper, lower)):
            with self.subTest(first=first["name"]):
                with self.assertRaisesRegex(ValueError, "duplicate registry provider"):
                    validator["compare_registry"](self.path, self.write_registry(first, second))

    def test_registry_drift_refuses_duplicate_json_members(self):
        self.write_history_for_drift("test.provider")
        registry = self.write_registry(self.registry_row("test.provider"))
        clean = registry.read_text(encoding="utf-8")
        examples = (
            ("format", clean.replace('"format":', '"format": "old-format", "format":', 1)),
            ("version", clean.replace('"version": 1', '"version": 2, "version": 1', 1)),
        )
        for key, document in examples:
            with self.subTest(key=key):
                self.assertNotEqual(document, clean)
                registry.write_text(document, encoding="utf-8")
                with self.assertRaisesRegex(ValueError, f"duplicate registry JSON member '{key}'"):
                    validator["compare_registry"](self.path, registry)
        registry.write_text(clean, encoding="utf-8")
        self.assertEqual(validator["compare_registry"](self.path, registry)["registry_count"], 1)

    def test_registry_drift_refuses_non_json_literals_in_ignored_fields(self):
        self.write_history_for_drift("test.provider")
        before = self.path.read_bytes()
        row = self.registry_row("test.provider") | {"notes": {"weight": 1.25}}
        registry = self.write_registry(row)
        clean = registry.read_text(encoding="utf-8")
        self.assertIn('"weight": 1.25', clean)
        for literal in ("NaN", "Infinity", "-Infinity"):
            with self.subTest(literal=literal):
                dirty = clean.replace('"weight": 1.25', f'"weight": {literal}')
                registry.write_text(dirty, encoding="utf-8")
                with self.assertRaisesRegex(ValueError, f"non-JSON numeric literal {literal}"):
                    validator["compare_registry"](self.path, registry)
                self.assertEqual(self.path.read_bytes(), before)
                self.assertEqual(registry.read_text(encoding="utf-8"), dirty)
        registry.write_text(clean, encoding="utf-8")
        result = validator["compare_registry"](self.path, registry)
        self.assertEqual(result["registry_count"], 1)
        self.assertEqual(result["changed_summary_fields"], {})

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

    def test_filesystem_shape_paths_fail_closed(self):
        # Boundary (#23640): missing/directory/overlong paths raise
        # ValueError, and a FIFO is refused instead of blocking in open.
        for bad in (self.path.parent / "missing.csv", self.path.parent,
                    self.path.parent / ("x" * 5000)):
            with self.subTest(bad=str(bad)[:40]):
                with self.assertRaisesRegex(ValueError, "catalogue path must be"):
                    validate_catalogue(bad)
        if hasattr(os, "mkfifo"):
            fifo = self.path.parent / "fifo"
            os.mkfifo(fifo)
            with self.assertRaisesRegex(ValueError, "catalogue path must be"):
                validate_catalogue(fifo)

    def test_malformed_csv_and_encoding_fail_closed(self):
        self.write(self.entry | {"name": "p" * 200000})
        with self.assertRaisesRegex(ValueError, "not valid CSV"):
            validate_catalogue(self.path)
        self.path.write_bytes(b"\xff\xfe not utf-8")
        with self.assertRaisesRegex(ValueError, "UTF-8"):
            validate_catalogue(self.path)

    def test_malformed_url_and_control_name_get_diagnostics(self):
        self.write(self.entry | {"registry_url": "https://[::1"})
        with self.assertRaisesRegex(ValueError, "registry_url needs a source URL"):
            validate_catalogue(self.path)
        self.write(self.entry | {"name": "bad\x00name"})
        with self.assertRaisesRegex(ValueError, "control-character provider name"):
            validate_catalogue(self.path)

    def test_blank_target_disposition_fails(self):
        self.write(self.entry | {"web": " "})
        with self.assertRaisesRegex(ValueError, "web needs an explicit disposition"):
            validate_catalogue(self.path)


    def test_padded_control_dispositions_and_case_variant_duplicates_fail(self):
        # Boundary (#23916): dispositions are unpadded printable
        # text, and a case-variant provider name is a duplicate.
        for disposition in ("  padded  ", "garbage\nforged: OK", "\x1b[31mred"):
            with self.subTest(disposition=repr(disposition)):
                self.write(self.entry | {"web": disposition})
                with self.assertRaisesRegex(ValueError, "web needs an explicit disposition"):
                    validate_catalogue(self.path)
        self.write(self.entry, self.entry | {"name": "TEST.PROVIDER"})
        with self.assertRaisesRegex(ValueError, "duplicate provider"):
            validate_catalogue(self.path)


    def test_provider_name_format_is_enforced(self):
        # Boundary (#23993): the dotted-identifier format was only a
        # comment; spaces/slashes/empty segments/leading digits passed.
        for bad in ("UPPER CASE", "a..b", ".a", "a.", "a/b", "a b",
                    "9lives", "a_b", "a-b", "caf\u00e9.x"):
            with self.subTest(name=bad):
                self.write(self.entry | {"name": bad})
                with self.assertRaisesRegex(
                    ValueError, "provider name must be a dotted identifier"
                ):
                    validate_catalogue(self.path)
        for good in ("time.now", "Key", "RocJson", "random.u64",
                     "client.file.read"):
            with self.subTest(name=good):
                self.write(self.entry | {"name": good})
                self.assertEqual(validate_catalogue(self.path), 1)


if __name__ == "__main__":
    unittest.main()
