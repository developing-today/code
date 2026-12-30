#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based audit tests for `id_store::license_evidence` (run 084939).
//!
//! Covers exhaustive `LicenseEvidence::status` classification across all
//! `(declared, detected)` combinations, non-rewriting immutability, and
//! `DetectorCorrection::corrected_evidence` lineage/error precedence.
//!
//! Refs #20785.

use id_store::license_evidence::{
    CorrectionError, DetectorAssertion, DetectorCorrection, LicenseDetection, LicenseEvidence,
    LicenseEvidenceStatus,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_license_evidence_status_classification_total_and_exact(
        declared in prop::option::of("[A-Za-z0-9.-]{1,16}"),
        det_kind in 0u8..3,
        det_expr in "[A-Za-z0-9.-]{1,16}",
    ) {
        let detected = match det_kind {
            0 => LicenseDetection::NotRun,
            1 => LicenseDetection::Unknown,
            _ => LicenseDetection::Expression(det_expr.as_str()),
        };
        let evidence = LicenseEvidence {
            declared: declared.as_deref(),
            detected,
        };
        let status = evidence.status();

        match (declared.as_deref(), detected) {
            (None, LicenseDetection::NotRun) => {
                prop_assert_eq!(status, LicenseEvidenceStatus::Unobserved);
            }
            (Some(_), LicenseDetection::NotRun) => {
                prop_assert_eq!(status, LicenseEvidenceStatus::DeclaredOnly);
            }
            (None, LicenseDetection::Unknown) => {
                prop_assert_eq!(status, LicenseEvidenceStatus::Unknown);
            }
            (Some(_), LicenseDetection::Unknown) => {
                prop_assert_eq!(status, LicenseEvidenceStatus::DeclaredWithUnknownDetection);
            }
            (None, LicenseDetection::Expression(_)) => {
                prop_assert_eq!(status, LicenseEvidenceStatus::DetectedOnly);
            }
            (Some(d), LicenseDetection::Expression(e)) if d == e => {
                prop_assert_eq!(status, LicenseEvidenceStatus::Agree);
            }
            (Some(_), LicenseDetection::Expression(_)) => {
                prop_assert_eq!(status, LicenseEvidenceStatus::Disagree);
            }
        }
    }

    #[test]
    fn prop_detector_correction_lineage_and_error_precedence(
        prev_id in "[a-z0-9-]{1,12}",
        new_id in "[a-z0-9-]{1,12}",
        rev_a in "[a-z0-9-]{1,12}",
        rev_b in "[a-z0-9-]{1,12}",
        declared in prop::option::of("[A-Za-z0-9.-]{1,12}"),
        prev_expr in "[A-Za-z0-9.-]{1,12}",
        new_expr in "[A-Za-z0-9.-]{1,12}",
    ) {
        let previous = DetectorAssertion {
            id: prev_id.as_str(),
            artifact_revision: rev_a.as_str(),
            classifier_profile: "scanner/1",
            detected: LicenseDetection::Expression(prev_expr.as_str()),
        };

        // 1. Valid correction when supersedes == prev_id, new_id != prev_id, same revision.
        if new_id != prev_id {
            let valid = DetectorCorrection {
                supersedes: prev_id.as_str(),
                assertion: DetectorAssertion {
                    id: new_id.as_str(),
                    artifact_revision: rev_a.as_str(),
                    classifier_profile: "scanner/2",
                    detected: LicenseDetection::Expression(new_expr.as_str()),
                },
            };
            let updated = valid
                .corrected_evidence(&previous, declared.as_deref())
                .unwrap();
            prop_assert_eq!(updated.declared, declared.as_deref());
            prop_assert_eq!(
                updated.detected,
                LicenseDetection::Expression(new_expr.as_str())
            );
        }

        // 2. WrongPredecessor takes precedence over ReusedId / DifferentRevision / NotRun.
        let wrong_sup = format!("{prev_id}-wrong");
        let err_pred = DetectorCorrection {
            supersedes: wrong_sup.as_str(),
            assertion: DetectorAssertion {
                id: prev_id.as_str(),
                artifact_revision: rev_b.as_str(),
                classifier_profile: "scanner/2",
                detected: LicenseDetection::NotRun,
            },
        }
        .corrected_evidence(&previous, declared.as_deref())
        .unwrap_err();
        prop_assert_eq!(err_pred, CorrectionError::WrongPredecessor);

        // 3. ReusedId takes precedence over DifferentRevision / NotRun.
        let err_reused = DetectorCorrection {
            supersedes: prev_id.as_str(),
            assertion: DetectorAssertion {
                id: prev_id.as_str(),
                artifact_revision: rev_b.as_str(),
                classifier_profile: "scanner/2",
                detected: LicenseDetection::NotRun,
            },
        }
        .corrected_evidence(&previous, declared.as_deref())
        .unwrap_err();
        prop_assert_eq!(err_reused, CorrectionError::ReusedId);

        // 4. DifferentRevision takes precedence over DetectionNotRun when new_id != prev_id.
        if new_id != prev_id && rev_b != rev_a {
            let err_rev = DetectorCorrection {
                supersedes: prev_id.as_str(),
                assertion: DetectorAssertion {
                    id: new_id.as_str(),
                    artifact_revision: rev_b.as_str(),
                    classifier_profile: "scanner/2",
                    detected: LicenseDetection::NotRun,
                },
            }
            .corrected_evidence(&previous, declared.as_deref())
            .unwrap_err();
            prop_assert_eq!(err_rev, CorrectionError::DifferentRevision);
        }

        // 5. DetectionNotRun when either previous or replacement is NotRun.
        if new_id != prev_id {
            let prev_not_run = DetectorAssertion {
                detected: LicenseDetection::NotRun,
                ..previous
            };
            let err_prev_nr = DetectorCorrection {
                supersedes: prev_id.as_str(),
                assertion: DetectorAssertion {
                    id: new_id.as_str(),
                    artifact_revision: rev_a.as_str(),
                    classifier_profile: "scanner/2",
                    detected: LicenseDetection::Unknown,
                },
            }
            .corrected_evidence(&prev_not_run, declared.as_deref())
            .unwrap_err();
            prop_assert_eq!(err_prev_nr, CorrectionError::DetectionNotRun);

            let err_new_nr = DetectorCorrection {
                supersedes: prev_id.as_str(),
                assertion: DetectorAssertion {
                    id: new_id.as_str(),
                    artifact_revision: rev_a.as_str(),
                    classifier_profile: "scanner/2",
                    detected: LicenseDetection::NotRun,
                },
            }
            .corrected_evidence(&previous, declared.as_deref())
            .unwrap_err();
            prop_assert_eq!(err_new_nr, CorrectionError::DetectionNotRun);
        }
    }
}
