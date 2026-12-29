"""RFC 9334 RATS topology/appraisal tests (#25947)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rats_attestation_topology.py"
spec = importlib.util.spec_from_file_location("rats_attestation_topology", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

ROLES = mod.REQUIRED_ROLES
GOOD_APPRAISAL = dict(
    evidence_age_seconds=5,
    max_evidence_age_seconds=60,
    nonce_matches=True,
    reference_values_present=True,
    endorsement_present=True,
    trust_anchor_age_seconds=3600,
    max_trust_anchor_age_seconds=86400,
    claims={"boot_state"},
    required_claims={"boot_state"},
)


class RatsTopologyTest(unittest.TestCase):
    def test_passport_clean(self):
        self.assertEqual(
            mod.validate_topology(
                "passport",
                roles=ROLES,
                evidence_seen_by={"attester", "verifier"},
                result_seen_by={"verifier", "relying_party"},
            ),
            [],
        )

    def test_passport_rp_seeing_evidence_flagged(self):
        findings = mod.validate_topology(
            "passport",
            roles=ROLES,
            evidence_seen_by={"attester", "verifier", "relying_party"},
            result_seen_by={"relying_party"},
        )
        self.assertTrue(any("passport" in f for f in findings))

    def test_background_check_requires_rp_forwarding(self):
        findings = mod.validate_topology(
            "background-check",
            roles=ROLES,
            evidence_seen_by={"attester", "verifier"},
            result_seen_by={"relying_party"},
        )
        self.assertTrue(any("background-check" in f for f in findings))
        self.assertEqual(
            mod.validate_topology(
                "background-check",
                roles=ROLES,
                evidence_seen_by={"attester", "relying_party", "verifier"},
                result_seen_by={"verifier", "relying_party"},
            ),
            [],
        )

    def test_missing_role_and_unknown_topology(self):
        findings = mod.validate_topology(
            "passport",
            roles={"attester", "verifier", "relying_party"},
            evidence_seen_by={"verifier"},
            result_seen_by={"relying_party"},
        )
        self.assertTrue(any("endorser" in f for f in findings))
        self.assertTrue(
            mod.validate_topology(
                "mesh", roles=ROLES, evidence_seen_by=set(), result_seen_by=set()
            )
        )

    def test_appraisal_accepts_fresh_complete(self):
        accepted, failures = mod.appraise(**GOOD_APPRAISAL)
        self.assertTrue(accepted)
        self.assertEqual(failures, [])

    def test_appraisal_nonce_and_age_gates(self):
        accepted, failures = mod.appraise(
            **{**GOOD_APPRAISAL, "nonce_matches": False, "evidence_age_seconds": 3600}
        )
        self.assertFalse(accepted)
        self.assertEqual(len(failures), 2)

    def test_appraisal_missing_reference_and_endorsement(self):
        accepted, failures = mod.appraise(
            **{
                **GOOD_APPRAISAL,
                "reference_values_present": False,
                "endorsement_present": False,
            }
        )
        self.assertFalse(accepted)
        self.assertEqual(len(failures), 2)

    def test_appraisal_stale_trust_anchor_and_missing_claim(self):
        accepted, failures = mod.appraise(
            **{**GOOD_APPRAISAL, "trust_anchor_age_seconds": 10**7, "claims": set()}
        )
        self.assertFalse(accepted)
        self.assertTrue(any("trust anchor" in f for f in failures))
        self.assertTrue(any("required claims" in f for f in failures))


if __name__ == "__main__":
    unittest.main()
