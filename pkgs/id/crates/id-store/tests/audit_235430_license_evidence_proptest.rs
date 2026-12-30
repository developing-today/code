#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::license_evidence`.
//!
//! Verifies exhaustive 7-state `LicenseEvidence::status` partitioning without
//! input rewriting, valid `DetectorCorrection::corrected_evidence` lineage
//! transitions, and all four `CorrectionError` rejection branches.

use id_store::license_evidence::{
    CorrectionError, DetectorAssertion, DetectorCorrection, LicenseDetection, LicenseEvidence,
    LicenseEvidenceStatus,
};
use proptest::prelude::*;

fn arb_expr() -> impl Strategy<Value = String> {
    "[A-Za-z0-9.+-]{1,24}"
}

proptest! {
    #[test]
    fn prop_license_evidence_status_partition_and_non_rewriting(
        declared in prop::option::of(arb_expr()),
        detected_kind in 0u8..3,
        detected_expr in arb_expr(),
    ) {
        let detected = match detected_kind {
            0 => LicenseDetection::NotRun,
            1 => LicenseDetection::Unknown,
            _ => LicenseDetection::Expression(detected_expr.as_str()),
        };
        let evidence = LicenseEvidence {
            declared: declared.as_deref(),
            detected,
        };
        let status = evidence.status();

        let expected = match (declared.as_deref(), detected) {
            (None, LicenseDetection::NotRun) => LicenseEvidenceStatus::Unobserved,
            (Some(_), LicenseDetection::NotRun) => LicenseEvidenceStatus::DeclaredOnly,
            (None, LicenseDetection::Unknown) => LicenseEvidenceStatus::Unknown,
            (Some(_), LicenseDetection::Unknown) => {
                LicenseEvidenceStatus::DeclaredWithUnknownDetection
            }
            (None, LicenseDetection::Expression(_)) => LicenseEvidenceStatus::DetectedOnly,
            (Some(d), LicenseDetection::Expression(e)) if d == e => LicenseEvidenceStatus::Agree,
            (Some(_), LicenseDetection::Expression(_)) => LicenseEvidenceStatus::Disagree,
        };

        prop_assert_eq!(status, expected);
        prop_assert_eq!(evidence.declared, declared.as_deref());
        prop_assert_eq!(evidence.detected, detected);
    }

    #[test]
    fn prop_detector_correction_accepts_valid_lineage_and_preserves_declared(
        prev_id in arb_expr(),
        new_id in arb_expr(),
        revision in arb_expr(),
        old_expr in arb_expr(),
        new_expr in arb_expr(),
        declared in prop::option::of(arb_expr()),
        use_unknown_new in any::<bool>(),
    ) {
        prop_assume!(prev_id != new_id);
        let previous = DetectorAssertion {
            id: &prev_id,
            artifact_revision: &revision,
            classifier_profile: "scanner/1",
            detected: LicenseDetection::Expression(&old_expr),
        };
        let new_detected = if use_unknown_new {
            LicenseDetection::Unknown
        } else {
            LicenseDetection::Expression(&new_expr)
        };
        let correction = DetectorCorrection {
            supersedes: &prev_id,
            assertion: DetectorAssertion {
                id: &new_id,
                artifact_revision: &revision,
                classifier_profile: "scanner/2",
                detected: new_detected,
            },
        };

        let revised = correction
            .corrected_evidence(&previous, declared.as_deref())
            .unwrap();
        prop_assert_eq!(revised.declared, declared.as_deref());
        prop_assert_eq!(revised.detected, new_detected);
    }

    #[test]
    fn prop_detector_correction_rejects_all_invalid_lineage_cases(
        prev_id in arb_expr(),
        other_id in arb_expr(),
        rev_a in arb_expr(),
        rev_b in arb_expr(),
        expr in arb_expr(),
    ) {
        prop_assume!(prev_id != other_id);
        prop_assume!(rev_a != rev_b);

        let previous = DetectorAssertion {
            id: &prev_id,
            artifact_revision: &rev_a,
            classifier_profile: "scanner/1",
            detected: LicenseDetection::Expression(&expr),
        };

        // WrongPredecessor
        let wrong_pred = DetectorCorrection {
            supersedes: &other_id,
            assertion: DetectorAssertion {
                id: &other_id,
                artifact_revision: &rev_a,
                classifier_profile: "scanner/2",
                detected: LicenseDetection::Expression(&expr),
            },
        };
        prop_assert_eq!(
            wrong_pred.corrected_evidence(&previous, None),
            Err(CorrectionError::WrongPredecessor)
        );

        // ReusedId
        let reused = DetectorCorrection {
            supersedes: &prev_id,
            assertion: previous,
        };
        prop_assert_eq!(
            reused.corrected_evidence(&previous, None),
            Err(CorrectionError::ReusedId)
        );

        // DifferentRevision
        let diff_rev = DetectorCorrection {
            supersedes: &prev_id,
            assertion: DetectorAssertion {
                id: &other_id,
                artifact_revision: &rev_b,
                classifier_profile: "scanner/2",
                detected: LicenseDetection::Expression(&expr),
            },
        };
        prop_assert_eq!(
            diff_rev.corrected_evidence(&previous, None),
            Err(CorrectionError::DifferentRevision)
        );

        // DetectionNotRun on new assertion
        let not_run_new = DetectorCorrection {
            supersedes: &prev_id,
            assertion: DetectorAssertion {
                id: &other_id,
                artifact_revision: &rev_a,
                classifier_profile: "scanner/2",
                detected: LicenseDetection::NotRun,
            },
        };
        prop_assert_eq!(
            not_run_new.corrected_evidence(&previous, None),
            Err(CorrectionError::DetectionNotRun)
        );

        // DetectionNotRun on previous assertion
        let prev_not_run = DetectorAssertion {
            detected: LicenseDetection::NotRun,
            ..previous
        };
        let valid_new = DetectorCorrection {
            supersedes: &prev_id,
            assertion: DetectorAssertion {
                id: &other_id,
                artifact_revision: &rev_a,
                classifier_profile: "scanner/2",
                detected: LicenseDetection::Expression(&expr),
            },
        };
        prop_assert_eq!(
            valid_new.corrected_evidence(&prev_not_run, None),
            Err(CorrectionError::DetectionNotRun)
        );
    }
}
