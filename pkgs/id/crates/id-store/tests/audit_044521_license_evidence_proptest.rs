#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::license_evidence` (run 044521).
//!
//! Covers exhaustive `LicenseEvidence::status` classification over arbitrary
//! expressions, strict separation of `NotRun` vs. `Unknown`, valid correction
//! preservation, and `DetectorCorrection::corrected_evidence` error precedence.

use id_store::license_evidence::{
    CorrectionError, DetectorAssertion, DetectorCorrection, LicenseDetection, LicenseEvidence,
    LicenseEvidenceStatus,
};
use proptest::prelude::*;

fn token_str() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[A-Za-z0-9._+-]{1,24}").unwrap()
}

proptest! {
    #[test]
    fn evidence_status_classifies_all_declared_and_detected_combinations(
        declared in proptest::option::of(token_str()),
        det_mode in 0u8..3u8,
        det_expr in token_str(),
    ) {
        let detected = match det_mode {
            0 => LicenseDetection::NotRun,
            1 => LicenseDetection::Unknown,
            _ => LicenseDetection::Expression(det_expr.as_str()),
        };
        let evidence = LicenseEvidence {
            declared: declared.as_deref(),
            detected,
        };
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
        prop_assert_eq!(evidence.status(), expected);
    }

    #[test]
    fn valid_correction_preserves_declared_and_adopts_new_detection(
        old_id in token_str(),
        new_id in token_str(),
        rev in token_str(),
        old_profile in token_str(),
        new_profile in token_str(),
        old_expr in token_str(),
        new_expr in token_str(),
        declared in proptest::option::of(token_str()),
        new_is_unknown in any::<bool>(),
    ) {
        prop_assume!(old_id != new_id);
        let previous = DetectorAssertion {
            id: old_id.as_str(),
            artifact_revision: rev.as_str(),
            classifier_profile: old_profile.as_str(),
            detected: LicenseDetection::Expression(old_expr.as_str()),
        };
        let new_detected = if new_is_unknown {
            LicenseDetection::Unknown
        } else {
            LicenseDetection::Expression(new_expr.as_str())
        };
        let correction = DetectorCorrection {
            supersedes: previous.id,
            assertion: DetectorAssertion {
                id: new_id.as_str(),
                artifact_revision: rev.as_str(),
                classifier_profile: new_profile.as_str(),
                detected: new_detected,
            },
        };
        let updated = correction
            .corrected_evidence(&previous, declared.as_deref())
            .unwrap();
        prop_assert_eq!(updated.declared, declared.as_deref());
        prop_assert_eq!(updated.detected, new_detected);
    }

    #[test]
    fn correction_error_precedence_is_strict_and_deterministic(
        old_id in token_str(),
        wrong_pred in token_str(),
        new_id in token_str(),
        old_rev in token_str(),
        new_rev in token_str(),
        profile in token_str(),
        expr in token_str(),
        declared in proptest::option::of(token_str()),
    ) {
        prop_assume!(wrong_pred != old_id && new_id != old_id && new_rev != old_rev);
        let previous_not_run = DetectorAssertion {
            id: old_id.as_str(),
            artifact_revision: old_rev.as_str(),
            classifier_profile: profile.as_str(),
            detected: LicenseDetection::NotRun,
        };
        let previous_ok = DetectorAssertion {
            detected: LicenseDetection::Expression(expr.as_str()),
            ..previous_not_run
        };

        // 1. WrongPredecessor beats ReusedId, DifferentRevision, and DetectionNotRun.
        let c1 = DetectorCorrection {
            supersedes: wrong_pred.as_str(),
            assertion: DetectorAssertion {
                id: old_id.as_str(),
                artifact_revision: new_rev.as_str(),
                classifier_profile: profile.as_str(),
                detected: LicenseDetection::NotRun,
            },
        };
        prop_assert_eq!(
            c1.corrected_evidence(&previous_not_run, declared.as_deref()),
            Err(CorrectionError::WrongPredecessor)
        );

        // 2. ReusedId beats DifferentRevision and DetectionNotRun.
        let c2 = DetectorCorrection {
            supersedes: old_id.as_str(),
            assertion: DetectorAssertion {
                id: old_id.as_str(),
                artifact_revision: new_rev.as_str(),
                classifier_profile: profile.as_str(),
                detected: LicenseDetection::NotRun,
            },
        };
        prop_assert_eq!(
            c2.corrected_evidence(&previous_not_run, declared.as_deref()),
            Err(CorrectionError::ReusedId)
        );

        // 3. DifferentRevision beats DetectionNotRun.
        let c3 = DetectorCorrection {
            supersedes: old_id.as_str(),
            assertion: DetectorAssertion {
                id: new_id.as_str(),
                artifact_revision: new_rev.as_str(),
                classifier_profile: profile.as_str(),
                detected: LicenseDetection::NotRun,
            },
        };
        prop_assert_eq!(
            c3.corrected_evidence(&previous_not_run, declared.as_deref()),
            Err(CorrectionError::DifferentRevision)
        );

        // 4. DetectionNotRun triggers if either previous or replacement is NotRun.
        let c4_prev = DetectorCorrection {
            supersedes: old_id.as_str(),
            assertion: DetectorAssertion {
                id: new_id.as_str(),
                artifact_revision: old_rev.as_str(),
                classifier_profile: profile.as_str(),
                detected: LicenseDetection::Expression(expr.as_str()),
            },
        };
        prop_assert_eq!(
            c4_prev.corrected_evidence(&previous_not_run, declared.as_deref()),
            Err(CorrectionError::DetectionNotRun)
        );

        let c4_new = DetectorCorrection {
            supersedes: old_id.as_str(),
            assertion: DetectorAssertion {
                id: new_id.as_str(),
                artifact_revision: old_rev.as_str(),
                classifier_profile: profile.as_str(),
                detected: LicenseDetection::NotRun,
            },
        };
        prop_assert_eq!(
            c4_new.corrected_evidence(&previous_ok, declared.as_deref()),
            Err(CorrectionError::DetectionNotRun)
        );
    }
}
