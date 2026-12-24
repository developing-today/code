import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import specialization_manifest as sm  # noqa: E402

VALID = {"schema": sm.SCHEMA, "tag": "feature-extended",
         "declared_features": ["raw_css", "raw_cookies"]}


class SpecializationManifestTest(unittest.TestCase):
    def test_valid_manifest(self):
        self.assertEqual(sm.validate_manifest(VALID), [])

    def test_wrong_schema_and_tag_rejected(self):
        errors = sm.validate_manifest({**VALID, "schema": "v0",
                                       "tag": "spicy"})
        self.assertTrue(any("schema" in e for e in errors), errors)
        self.assertTrue(any("tag" in e for e in errors), errors)

    def test_feature_above_tag_rejected(self):
        manifest = {"schema": sm.SCHEMA, "tag": "cosmetic-only",
                    "declared_features": ["local_fs_access"]}
        errors = sm.validate_manifest(manifest)
        self.assertTrue(any("requires tag rules-divergent" in e
                            for e in errors), errors)

    def test_rules_divergent_requires_justification(self):
        manifest = {"schema": sm.SCHEMA, "tag": "rules-divergent",
                    "declared_features": ["local_fs_access"]}
        self.assertTrue(any("justification" in e
                            for e in sm.validate_manifest(manifest)))
        manifest["justification"] = "offline archive editor"
        self.assertEqual(sm.validate_manifest(manifest), [])

    def test_unknown_feature_rejected(self):
        manifest = {**VALID, "declared_features": ["telepathy"]}
        self.assertTrue(any("unknown declared" in e
                            for e in sm.validate_manifest(manifest)))

    def test_pre_connect_allows_declared_within_host_max(self):
        allowed, reasons = sm.pre_connect(VALID, ["raw_css", "raw_cookies"])
        self.assertTrue(allowed, reasons)

    def test_pre_connect_denies_undeclared_and_over_host_max(self):
        allowed, reasons = sm.pre_connect(VALID, ["kitty_graphics"])
        self.assertFalse(allowed)
        self.assertTrue(any("undeclared" in r for r in reasons), reasons)
        allowed, reasons = sm.pre_connect(
            VALID, ["raw_css"], host_max_tag="ergonomic-enhanced")
        self.assertFalse(allowed)
        self.assertTrue(any("exceeds host maximum" in r for r in reasons),
                        reasons)


if __name__ == "__main__":
    unittest.main()
