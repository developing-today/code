import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tls13_floor_audit import audit, parse_version, validate_tls_config


class ValidateTlsConfigTest(unittest.TestCase):
    def test_default_and_explicit_13_pass(self):
        self.assertEqual([], validate_tls_config({}))
        self.assertEqual([], validate_tls_config({"min_version": "TLSv1_3"}))

    def test_below_floor_needs_documented_exception(self):
        self.assertTrue(validate_tls_config({"min_version": "1.2"}))
        self.assertEqual(
            [],
            validate_tls_config(
                {
                    "min_version": "1.2",
                    "legacy_exception": "legacy peer fleet, tracked in #1",
                }
            ),
        )

    def test_max_below_min_rejected(self):
        self.assertTrue(
            validate_tls_config({"min_version": "1.3", "max_version": "1.2"})
        )

    def test_exact_pin_needs_reason(self):
        self.assertTrue(
            validate_tls_config({"min_version": "1.3", "max_version": "1.3"})
        )
        self.assertEqual(
            [],
            validate_tls_config(
                {
                    "min_version": "1.3",
                    "max_version": "1.3",
                    "pin_reason": "interop matrix certifies 1.3 only",
                }
            ),
        )

    def test_classical_only_groups_block_pq_migration(self):
        self.assertTrue(
            validate_tls_config({"key_exchange_groups": ["X25519", "secp256r1"]})
        )
        self.assertEqual(
            [],
            validate_tls_config({"key_exchange_groups": ["X25519MLKEM768", "X25519"]}),
        )

    def test_unrecognised_version_rejected(self):
        self.assertTrue(validate_tls_config({"min_version": "ssl3"}))
        self.assertEqual((1, 3), parse_version(" TLS 1.3 "))


class AuditTest(unittest.TestCase):
    def test_sub_floor_config_flagged_marker_and_doc_exempt(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "svc.toml").write_text('min_tls_version = "1.2"\n')
            (root / "ok.toml").write_text(
                'min_tls_version = "1.2" # tls13-floor: allow legacy peer\n'
            )
            (root / "doc").mkdir()
            (root / "doc" / "x.toml").write_text('min_tls_version = "1.0"\n')
            findings = audit(root)
            self.assertEqual(1, len(findings))
            self.assertIn("svc.toml:1", findings[0])


if __name__ == "__main__":
    unittest.main()
