import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pkix_path_validation import validate_crl_signer, validate_path


def cert(subject, issuer, ca=False, path_len=None, usage=None, exts=None):
    return {
        "subject": subject,
        "issuer": issuer,
        "basic_constraints": {"ca": ca, "path_len": path_len},
        "key_usage": usage,
        "extensions": exts or [],
    }


ROOT = cert("Root", "Root", ca=True, usage={"keyCertSign", "cRLSign"})
LEAF = cert("leaf", "Root", usage={"digitalSignature"})


class PkixPathValidationTest(unittest.TestCase):
    def test_clean_path_passes(self):
        errors, warnings = validate_path([LEAF, ROOT])
        self.assertEqual([], errors)
        self.assertEqual([], warnings)

    def test_unknown_critical_extension_rejected(self):
        leaf = cert(
            "leaf",
            "Root",
            exts=[
                {"oid": "1.2.3.4", "critical": True},
                {"oid": "1.2.3.5", "critical": False},
                {"oid": "2.5.29.17", "critical": True},
            ],
        )
        errors, _ = validate_path([leaf, ROOT])
        self.assertEqual(1, len(errors))
        self.assertIn("1.2.3.4", errors[0])

    def test_path_len_zero_intermediate_issues_leaf_only(self):
        inter = cert("Inter", "Root", ca=True, path_len=0, usage={"keyCertSign"})
        leaf = cert("leaf", "Inter")
        errors, _ = validate_path([leaf, inter, ROOT])
        self.assertEqual([], errors)
        sub = cert("Sub", "Inter", ca=True, usage={"keyCertSign"})
        leaf2 = cert("leaf", "Sub")
        errors, _ = validate_path([leaf2, sub, inter, ROOT])
        self.assertTrue(any("pathLenConstraint 0" in e for e in errors))

    def test_path_len_counts_ca_below(self):
        root = cert("Root", "Root", ca=True, path_len=1, usage={"keyCertSign"})
        inter = cert("Inter", "Root", ca=True, usage={"keyCertSign"})
        sub = cert("Sub", "Inter", ca=True, usage={"keyCertSign"})
        leaf = cert("leaf", "Sub")
        errors, _ = validate_path([leaf, sub, inter, root])
        self.assertTrue(any("pathLenConstraint 1" in e for e in errors))

    def test_issuer_must_be_ca_with_keycertsign(self):
        not_ca = cert("Inter", "Root", ca=False)
        errors, _ = validate_path([cert("leaf", "Inter"), not_ca, ROOT])
        self.assertTrue(any("not a CA" in e for e in errors))
        no_sign = cert("Inter", "Root", ca=True, usage={"digitalSignature"})
        errors, _ = validate_path([cert("leaf", "Inter"), no_sign, ROOT])
        self.assertTrue(any("keyCertSign" in e for e in errors))

    def test_crl_signer_requires_crlsign(self):
        errors, _ = validate_crl_signer(ROOT)
        self.assertEqual([], errors)
        no_crl = cert("Inter", "Root", ca=True, usage={"keyCertSign"})
        errors, _ = validate_crl_signer(no_crl)
        self.assertTrue(any("cRLSign" in e for e in errors))
        errors, warnings = validate_crl_signer(
            cert("Inter", "Root", ca=True, usage=None)
        )
        self.assertEqual([], errors)
        self.assertTrue(warnings)

    def test_chain_mismatch_and_path_len_on_leaf(self):
        errors, _ = validate_path([cert("leaf", "Other"), ROOT])
        self.assertTrue(any("does not match" in e for e in errors))
        leaf = cert("leaf", "Root", ca=False, path_len=0)
        errors, _ = validate_path([leaf, ROOT])
        self.assertTrue(any("cA is false" in e for e in errors))


if __name__ == "__main__":
    unittest.main()
