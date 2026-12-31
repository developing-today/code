//! Pass-5 property-based audit tests for `id_store::license_evidence`.
//!
//! Run telemetry: model=Gemini, utc=2026-12-31T01:42:56Z, local=2026-12-30T19:42:56-06:00.
//! Refs #20785.
//!
//! ABI drift-audit scope (Run 229, 2026-12-31T18:11:50Z):
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at `82fc60566434`.
//! This file is a pure Rust `id-store` license evidence property-based test suite with no FFI exports,
//! host shims, or Roc platform bindings; zero ABI drift found (Refs #20792, Refs #20785).

#![forbid(unsafe_code)]

use id_store::license_evidence::{
    CorrectionError, DetectorAssertion, DetectorCorrection, LicenseDetection, LicenseEvidence,
    LicenseEvidenceStatus,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_status_exhaustive_classification_without_rewriting(
        declared in proptest::option::of("[A-Za-z0-9.+ -]{0,24}"),
        detected_kind in 0u8..3u8,
        detected_expr in "[A-Za-z0-9.+ -]{0,24}",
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
        prop_assert_eq!(evidence.declared, declared.as_deref());
        prop_assert_eq!(evidence.detected, detected);
        let evidence_debug = format!("{evidence:?}");
        prop_assert!(!evidence_debug.is_empty());
    }

    #[test]
    fn prop_case_and_whitespace_changes_produce_disagree(base in "[a-z]{1,16}") {
        let upper = base.to_ascii_uppercase();
        let padded = format!(" {base}");

        let upper_ev = LicenseEvidence {
            declared: Some(base.as_str()),
            detected: LicenseDetection::Expression(upper.as_str()),
        };
        prop_assert_eq!(upper_ev.status(), LicenseEvidenceStatus::Disagree);

        let padded_ev = LicenseEvidence {
            declared: Some(base.as_str()),
            detected: LicenseDetection::Expression(padded.as_str()),
        };
        prop_assert_eq!(padded_ev.status(), LicenseEvidenceStatus::Disagree);
    }

    #[test]
    fn prop_valid_correction_replaces_detection_and_preserves_declared(
        prev_id in "[a-z0-9-]{1,16}",
        next_id in "[a-z0-9-]{1,16}",
        rev in "[a-z0-9-]{1,16}",
        prev_prof in "[a-z0-9/]{1,16}",
        next_prof in "[a-z0-9/]{1,16}",
        declared in proptest::option::of("[A-Za-z0-9.-]{1,16}"),
        prev_expr in "[A-Za-z0-9.-]{1,16}",
        next_expr in "[A-Za-z0-9.-]{1,16}",
        prev_unknown in any::<bool>(),
        next_unknown in any::<bool>(),
    ) {
        prop_assume!(prev_id != next_id);

        let prev_detected = if prev_unknown {
            LicenseDetection::Unknown
        } else {
            LicenseDetection::Expression(prev_expr.as_str())
        };
        let next_detected = if next_unknown {
            LicenseDetection::Unknown
        } else {
            LicenseDetection::Expression(next_expr.as_str())
        };

        let previous = DetectorAssertion {
            id: prev_id.as_str(),
            artifact_revision: rev.as_str(),
            classifier_profile: prev_prof.as_str(),
            detected: prev_detected,
        };
        let next = DetectorAssertion {
            id: next_id.as_str(),
            artifact_revision: rev.as_str(),
            classifier_profile: next_prof.as_str(),
            detected: next_detected,
        };
        let correction = DetectorCorrection {
            supersedes: prev_id.as_str(),
            assertion: next,
        };

        let updated = correction
            .corrected_evidence(&previous, declared.as_deref())
            .map_err(|err| TestCaseError::fail(format!("unexpected correction error: {err:?}")))?;
        prop_assert_eq!(updated.declared, declared.as_deref());
        prop_assert_eq!(updated.detected, next_detected);
        prop_assert_eq!(previous.detected, prev_detected);
    }

    #[test]
    fn prop_correction_error_precedence_is_deterministic(
        wrong_pred in any::<bool>(),
        reused_id in any::<bool>(),
        diff_rev in any::<bool>(),
        prev_not_run in any::<bool>(),
        next_not_run in any::<bool>(),
    ) {
        prop_assume!(wrong_pred || reused_id || diff_rev || prev_not_run || next_not_run);

        let previous = DetectorAssertion {
            id: "assert-1",
            artifact_revision: "rev-a",
            classifier_profile: "scanner/1",
            detected: if prev_not_run {
                LicenseDetection::NotRun
            } else {
                LicenseDetection::Expression("MIT")
            },
        };
        let correction = DetectorCorrection {
            supersedes: if wrong_pred { "other-id" } else { "assert-1" },
            assertion: DetectorAssertion {
                id: if reused_id { "assert-1" } else { "assert-2" },
                artifact_revision: if diff_rev { "rev-b" } else { "rev-a" },
                classifier_profile: "scanner/2",
                detected: if next_not_run {
                    LicenseDetection::NotRun
                } else {
                    LicenseDetection::Expression("Apache-2.0")
                },
            },
        };

        let expected = if wrong_pred {
            CorrectionError::WrongPredecessor
        } else if reused_id {
            CorrectionError::ReusedId
        } else if diff_rev {
            CorrectionError::DifferentRevision
        } else {
            CorrectionError::DetectionNotRun
        };

        prop_assert_eq!(
            correction.corrected_evidence(&previous, Some("MIT")),
            Err(expected)
        );
    }

    #[test]
    fn prop_chained_two_step_correction_preserves_lineage(
        rev in "[a-z0-9-]{1,16}",
        expr_a in "[A-Za-z0-9.-]{1,16}",
        expr_b in "[A-Za-z0-9.-]{1,16}",
        expr_c in "[A-Za-z0-9.-]{1,16}",
    ) {
        let a = DetectorAssertion {
            id: "det-a",
            artifact_revision: rev.as_str(),
            classifier_profile: "p/1",
            detected: LicenseDetection::Expression(expr_a.as_str()),
        };
        let b = DetectorAssertion {
            id: "det-b",
            artifact_revision: rev.as_str(),
            classifier_profile: "p/2",
            detected: LicenseDetection::Expression(expr_b.as_str()),
        };
        let c = DetectorAssertion {
            id: "det-c",
            artifact_revision: rev.as_str(),
            classifier_profile: "p/3",
            detected: LicenseDetection::Expression(expr_c.as_str()),
        };

        let step1 = DetectorCorrection {
            supersedes: a.id,
            assertion: b,
        }
        .corrected_evidence(&a, Some(expr_c.as_str()))
        .map_err(|err| TestCaseError::fail(format!("step1 failed: {err:?}")))?;
        prop_assert_eq!(step1.detected, b.detected);

        let step2 = DetectorCorrection {
            supersedes: b.id,
            assertion: c,
        }
        .corrected_evidence(&b, step1.declared)
        .map_err(|err| TestCaseError::fail(format!("step2 failed: {err:?}")))?;
        prop_assert_eq!(step2.status(), LicenseEvidenceStatus::Agree);
    }
}
