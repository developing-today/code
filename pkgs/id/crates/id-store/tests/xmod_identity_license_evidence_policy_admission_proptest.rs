//! Cross-module property-based integration tests covering `identity`,
//! `license_evidence`, `policy`, and `admission`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use proptest::prelude::*;

use id_store::admission::{AdmissionClaims, Annotation, HookId, OperationId};
use id_store::identity::{
    IDENTITY_KIND, age_lower_bound_ms, display_identity, is_identity_kind, pseudonym,
};
use id_store::license_evidence::{
    CorrectionError, DetectorAssertion, DetectorCorrection, LicenseDetection, LicenseEvidence,
    LicenseEvidenceStatus,
};
use id_store::policy::History;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn identity_pseudonym_display_and_age_lower_bound_invariants(
        author in prop::array::uniform32(any::<u8>()),
        name in "[a-zA-Z0-9_-]{1,24}",
        first_seen in 0u64..10_000_000,
        delta in 0u64..10_000_000,
    ) {
        prop_assert!(is_identity_kind(IDENTITY_KIND));
        prop_assert!(!is_identity_kind("not-identity"));

        let pseudo = pseudonym(&author);
        prop_assert!(pseudo.starts_with("user-"));
        prop_assert_eq!(pseudo.len(), 15);
        prop_assert!(pseudo[5..].chars().all(|c| c.is_ascii_hexdigit()));

        // Empty or None name falls back to pseudonym; non-empty name is preserved.
        prop_assert_eq!(display_identity(&author, None), pseudo.clone());
        prop_assert_eq!(display_identity(&author, Some("")), pseudo);
        prop_assert_eq!(display_identity(&author, Some(&name)), name);

        // Age lower bound is exact when now >= first_seen, None when first_seen > now or absent.
        prop_assert_eq!(age_lower_bound_ms(None, first_seen), None);
        prop_assert_eq!(
            age_lower_bound_ms(Some(first_seen), first_seen + delta),
            Some(delta)
        );
        if delta > 0 {
            prop_assert_eq!(age_lower_bound_ms(Some(first_seen + delta), first_seen), None);
        }
    }

    #[test]
    fn license_evidence_status_and_detector_correction_lineage_invariants(
        expr_a in "(MIT|Apache-2\\.0|BSD-3-Clause|GPL-3\\.0-only)",
        expr_b in "(MIT|Apache-2\\.0|BSD-3-Clause|GPL-3\\.0-only)",
        rev_a in "[0-9a-f]{16}",
        rev_b in "[0-9a-f]{16}",
    ) {
        // Exhaustive status matrix checks.
        prop_assert_eq!(
            LicenseEvidence {
                declared: None,
                detected: LicenseDetection::NotRun,
            }
            .status(),
            LicenseEvidenceStatus::Unobserved
        );
        prop_assert_eq!(
            LicenseEvidence {
                declared: Some(&expr_a),
                detected: LicenseDetection::NotRun,
            }
            .status(),
            LicenseEvidenceStatus::DeclaredOnly
        );
        prop_assert_eq!(
            LicenseEvidence {
                declared: None,
                detected: LicenseDetection::Unknown,
            }
            .status(),
            LicenseEvidenceStatus::Unknown
        );
        prop_assert_eq!(
            LicenseEvidence {
                declared: Some(&expr_a),
                detected: LicenseDetection::Unknown,
            }
            .status(),
            LicenseEvidenceStatus::DeclaredWithUnknownDetection
        );
        prop_assert_eq!(
            LicenseEvidence {
                declared: None,
                detected: LicenseDetection::Expression(&expr_a),
            }
            .status(),
            LicenseEvidenceStatus::DetectedOnly
        );
        let pair_status = LicenseEvidence {
            declared: Some(&expr_a),
            detected: LicenseDetection::Expression(&expr_b),
        }
        .status();
        if expr_a == expr_b {
            prop_assert_eq!(pair_status, LicenseEvidenceStatus::Agree);
        } else {
            prop_assert_eq!(pair_status, LicenseEvidenceStatus::Disagree);
        }

        // DetectorCorrection lineage validation.
        let prev = DetectorAssertion {
            id: "assert-1",
            artifact_revision: &rev_a,
            classifier_profile: "v1",
            detected: LicenseDetection::Expression(&expr_a),
        };
        let valid_next = DetectorAssertion {
            id: "assert-2",
            artifact_revision: &rev_a,
            classifier_profile: "v2",
            detected: LicenseDetection::Expression(&expr_b),
        };
        let corr = DetectorCorrection {
            supersedes: "assert-1",
            assertion: valid_next,
        };
        let revised = corr.corrected_evidence(&prev, Some(&expr_b)).unwrap();
        prop_assert_eq!(revised.status(), LicenseEvidenceStatus::Agree);

        // Wrong predecessor, reused ID, different revision, and NotRun are rejected.
        prop_assert_eq!(
            DetectorCorrection {
                supersedes: "wrong-id",
                assertion: valid_next,
            }
            .corrected_evidence(&prev, None),
            Err(CorrectionError::WrongPredecessor)
        );
        prop_assert_eq!(
            DetectorCorrection {
                supersedes: "assert-1",
                assertion: DetectorAssertion {
                    id: "assert-1",
                    ..valid_next
                },
            }
            .corrected_evidence(&prev, None),
            Err(CorrectionError::ReusedId)
        );
        if rev_a != rev_b {
            prop_assert_eq!(
                DetectorCorrection {
                    supersedes: "assert-1",
                    assertion: DetectorAssertion {
                        artifact_revision: &rev_b,
                        ..valid_next
                    },
                }
                .corrected_evidence(&prev, None),
                Err(CorrectionError::DifferentRevision)
            );
        }
        prop_assert_eq!(
            DetectorCorrection {
                supersedes: "assert-1",
                assertion: DetectorAssertion {
                    detected: LicenseDetection::NotRun,
                    ..valid_next
                },
            }
            .corrected_evidence(&prev, None),
            Err(CorrectionError::DetectionNotRun)
        );
    }

    #[test]
    fn admission_labels_claims_dedup_and_policy_history_roundtrip_invariants(
        op_id in "[a-zA-Z0-9._-]{1,32}",
        hook_id in "[a-zA-Z0-9._-]{1,32}",
        ns in "[a-zA-Z0-9._-]{1,24}",
        key in "[a-zA-Z0-9._-]{1,24}",
        val in prop::collection::vec(any::<u8>(), 0..64),
        authors in prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..8),
        recent_n in 1u32..1000,
    ) {
        let op = OperationId::new(op_id.clone()).unwrap();
        prop_assert_eq!(op.as_str(), op_id.as_str());
        prop_assert!(OperationId::new("").is_err());
        prop_assert!(OperationId::new("bad\nctrl").is_err());

        let hook = HookId::new(hook_id.clone()).unwrap();
        prop_assert_eq!(hook.as_str(), hook_id.as_str());
        prop_assert!(HookId::new("").is_err());

        let ann = Annotation::new(ns.clone(), key.clone(), val.clone()).unwrap();
        prop_assert_eq!(ann.namespace(), ns.as_str());
        prop_assert_eq!(ann.key(), key.as_str());
        prop_assert_eq!(ann.value(), val.as_slice());
        prop_assert!(Annotation::new("", "k", vec![]).is_err());
        prop_assert!(Annotation::new("ns", "", vec![]).is_err());

        // AdmissionClaims::bridge sorts and deduplicates author_keys deterministically.
        let mut with_dups = authors.clone();
        with_dups.extend(authors.iter().copied());
        let claims = AdmissionClaims::bridge(
            "peer-1",
            "binding-1",
            "topic-1",
            Some([9u8; 32]),
            with_dups,
        )
        .unwrap();
        prop_assert_eq!(claims.peer_id(), "peer-1");
        prop_assert_eq!(claims.binding_id(), "binding-1");
        prop_assert_eq!(claims.topic(), "topic-1");
        prop_assert_eq!(claims.peer_key(), Some(&[9u8; 32]));
        let mut expected = authors;
        expected.sort_unstable();
        expected.dedup();
        prop_assert_eq!(claims.author_keys(), expected.as_slice());

        // History policy serde JSON round-trip.
        for policy in [
            History::Full,
            History::Recent(recent_n),
            History::FromJoin,
            History::Causal,
        ] {
            let s = serde_json::to_string(&policy).unwrap();
            let rt: History = serde_json::from_str(&s).unwrap();
            prop_assert_eq!(rt, policy);
        }
    }
}
