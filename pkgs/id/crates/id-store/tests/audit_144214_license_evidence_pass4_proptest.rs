//! Pass 4 property-based audit suite for `id_store::license_evidence` (run `144214`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-30T14:42:14Z
//! - Local timestamp: 2026-12-30T08:42:14-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-30T14:42:14Z|2026-12-30T08:42:14-06:00`
//!
//! Invariants covered:
//! 1. Exhaustive `LicenseEvidence::status` classification matrix across `declared` (`None`/`Some`)
//!    and `detected` (`NotRun`/`Unknown`/`Expression`) including exact string `Agree` vs `Disagree`.
//! 2. `DetectorCorrection::corrected_evidence` precedence and lineage validation: `WrongPredecessor`
//!    -> `ReusedId` -> `DifferentRevision` -> `DetectionNotRun` -> `Ok(LicenseEvidence)`.
//! 3. Valid corrections preserve the caller-supplied `declared` expression and adopt the new
//!    assertion's `detected` value without mutating the prior `DetectorAssertion`.

use id_store::license_evidence::{
    CorrectionError, DetectorAssertion, DetectorCorrection, LicenseDetection, LicenseEvidence,
    LicenseEvidenceStatus,
};
use proptest::prelude::*;

fn expr_strategy() -> impl Strategy<Value = String> {
    "[A-Za-z0-9.+-]{1,24}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_license_evidence_status_matrix_is_total_and_exact(
        decl in prop::option::of(expr_strategy()),
        det_kind in 0u8..3u8,
        det_expr in expr_strategy(),
    ) {
        let detected = match det_kind {
            0 => LicenseDetection::NotRun,
            1 => LicenseDetection::Unknown,
            _ => LicenseDetection::Expression(det_expr.as_str()),
        };
        let evidence = LicenseEvidence {
            declared: decl.as_deref(),
            detected,
        };
        let expected = match (decl.as_deref(), detected) {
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
    fn prop_detector_correction_validates_lineage_and_error_precedence(
        prev_id in "[a-z0-9_-]{2,16}",
        new_id in "[a-z0-9_-]{2,16}",
        wrong_sup in "[a-z0-9_-]{2,16}",
        rev_a in "[a-f0-9]{8,16}",
        rev_b in "[a-f0-9]{8,16}",
        profile in "[a-z0-9.-]{2,12}",
        prev_expr in expr_strategy(),
        new_expr in expr_strategy(),
        declared in prop::option::of(expr_strategy()),
    ) {
        prop_assume!(prev_id != new_id);
        prop_assume!(wrong_sup != prev_id);
        prop_assume!(rev_a != rev_b);

        let previous = DetectorAssertion {
            id: &prev_id,
            artifact_revision: &rev_a,
            classifier_profile: &profile,
            detected: LicenseDetection::Expression(&prev_expr),
        };

        // 1. WrongPredecessor has highest precedence even when ID and revision also fail.
        let wrong_pred = DetectorCorrection {
            supersedes: &wrong_sup,
            assertion: DetectorAssertion {
                id: &prev_id,
                artifact_revision: &rev_b,
                classifier_profile: &profile,
                detected: LicenseDetection::NotRun,
            },
        };
        prop_assert_eq!(
            wrong_pred.corrected_evidence(&previous, declared.as_deref()),
            Err(CorrectionError::WrongPredecessor)
        );

        // 2. ReusedId precedes DifferentRevision and DetectionNotRun.
        let reused = DetectorCorrection {
            supersedes: &prev_id,
            assertion: DetectorAssertion {
                id: &prev_id,
                artifact_revision: &rev_b,
                classifier_profile: &profile,
                detected: LicenseDetection::NotRun,
            },
        };
        prop_assert_eq!(
            reused.corrected_evidence(&previous, declared.as_deref()),
            Err(CorrectionError::ReusedId)
        );

        // 3. DifferentRevision precedes DetectionNotRun.
        let diff_rev = DetectorCorrection {
            supersedes: &prev_id,
            assertion: DetectorAssertion {
                id: &new_id,
                artifact_revision: &rev_b,
                classifier_profile: &profile,
                detected: LicenseDetection::NotRun,
            },
        };
        prop_assert_eq!(
            diff_rev.corrected_evidence(&previous, declared.as_deref()),
            Err(CorrectionError::DifferentRevision)
        );

        // 4. DetectionNotRun triggers if either previous or replacement is NotRun.
        let not_run_new = DetectorCorrection {
            supersedes: &prev_id,
            assertion: DetectorAssertion {
                id: &new_id,
                artifact_revision: &rev_a,
                classifier_profile: &profile,
                detected: LicenseDetection::NotRun,
            },
        };
        prop_assert_eq!(
            not_run_new.corrected_evidence(&previous, declared.as_deref()),
            Err(CorrectionError::DetectionNotRun)
        );

        let previous_not_run = DetectorAssertion {
            detected: LicenseDetection::NotRun,
            ..previous
        };
        let valid_corr = DetectorCorrection {
            supersedes: &prev_id,
            assertion: DetectorAssertion {
                id: &new_id,
                artifact_revision: &rev_a,
                classifier_profile: &profile,
                detected: LicenseDetection::Expression(&new_expr),
            },
        };
        prop_assert_eq!(
            valid_corr.corrected_evidence(&previous_not_run, declared.as_deref()),
            Err(CorrectionError::DetectionNotRun)
        );

        // 5. Valid correction yields expected LicenseEvidence.
        let ok = valid_corr.corrected_evidence(&previous, declared.as_deref());
        prop_assert_eq!(
            ok,
            Ok(LicenseEvidence {
                declared: declared.as_deref(),
                detected: LicenseDetection::Expression(&new_expr),
            })
        );
    }
}
