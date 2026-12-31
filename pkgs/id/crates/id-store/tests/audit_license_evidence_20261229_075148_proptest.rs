#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based audit tests for `id_store::license_evidence`.
//!
//! Producer batch: `id-store-audit-license-evidence-20261229-075148-v1` (Refs #4405).

use id_store::license_evidence::{
    CorrectionError, DetectorAssertion, DetectorCorrection, LicenseDetection, LicenseEvidence,
    LicenseEvidenceStatus,
};
use proptest::prelude::*;

#[derive(Clone, Debug, Eq, PartialEq)]
enum OwnedDetection {
    NotRun,
    Unknown,
    Expression(String),
}

impl OwnedDetection {
    fn as_ref(&self) -> LicenseDetection<'_> {
        match self {
            Self::NotRun => LicenseDetection::NotRun,
            Self::Unknown => LicenseDetection::Unknown,
            Self::Expression(expr) => LicenseDetection::Expression(expr.as_str()),
        }
    }
}

fn arb_expr() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just(String::from("MIT")),
        Just(String::from("Apache-2.0")),
        Just(String::from("MIT OR Apache-2.0")),
        "[A-Za-z0-9.+ -]{1,24}",
    ]
}

fn arb_ident() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "[a-z0-9/_-]{1,20}",
    ]
}

fn arb_detection() -> impl Strategy<Value = OwnedDetection> {
    prop_oneof![
        Just(OwnedDetection::NotRun),
        Just(OwnedDetection::Unknown),
        arb_expr().prop_map(OwnedDetection::Expression),
    ]
}

fn arb_non_not_run_detection() -> impl Strategy<Value = OwnedDetection> {
    prop_oneof![
        Just(OwnedDetection::Unknown),
        arb_expr().prop_map(OwnedDetection::Expression),
    ]
}

fn expected_status(declared: Option<&str>, detected: LicenseDetection<'_>) -> LicenseEvidenceStatus {
    match (declared, detected) {
        (None, LicenseDetection::NotRun) => LicenseEvidenceStatus::Unobserved,
        (Some(_), LicenseDetection::NotRun) => LicenseEvidenceStatus::DeclaredOnly,
        (None, LicenseDetection::Unknown) => LicenseEvidenceStatus::Unknown,
        (Some(_), LicenseDetection::Unknown) => LicenseEvidenceStatus::DeclaredWithUnknownDetection,
        (None, LicenseDetection::Expression(_)) => LicenseEvidenceStatus::DetectedOnly,
        (Some(d), LicenseDetection::Expression(e)) if d == e => LicenseEvidenceStatus::Agree,
        (Some(_), LicenseDetection::Expression(_)) => LicenseEvidenceStatus::Disagree,
    }
}

proptest! {
    #[test]
    fn status_exhaustive_partition_is_deterministic_and_non_mutating(
        declared in prop::option::of(arb_expr()),
        detected in arb_detection(),
    ) {
        let declared_ref = declared.as_deref();
        let detected_ref = detected.as_ref();
        let evidence = LicenseEvidence {
            declared: declared_ref,
            detected: detected_ref,
        };

        let first = evidence.status();
        let second = evidence.status();
        prop_assert_eq!(first, second);
        prop_assert_eq!(first, expected_status(declared_ref, detected_ref));
        prop_assert_eq!(evidence.declared, declared_ref);
        prop_assert_eq!(evidence.detected, detected_ref);
    }

    #[test]
    fn status_uses_exact_string_equality_not_normalization(
        base in "[A-Za-z][A-Za-z0-9.-]{1,16}",
        pad in "[ \t]{1,3}",
    ) {
        let padded = format!("{pad}{base}");
        let trailing = format!("{base}{pad}");

        let exact = LicenseEvidence {
            declared: Some(base.as_str()),
            detected: LicenseDetection::Expression(base.as_str()),
        };
        prop_assert_eq!(exact.status(), LicenseEvidenceStatus::Agree);

        let lead_diff = LicenseEvidence {
            declared: Some(base.as_str()),
            detected: LicenseDetection::Expression(padded.as_str()),
        };
        prop_assert_eq!(lead_diff.status(), LicenseEvidenceStatus::Disagree);

        let trail_diff = LicenseEvidence {
            declared: Some(trailing.as_str()),
            detected: LicenseDetection::Expression(base.as_str()),
        };
        prop_assert_eq!(trail_diff.status(), LicenseEvidenceStatus::Disagree);

        let swapped_case = base.to_ascii_lowercase();
        let upper_case = base.to_ascii_uppercase();
        if swapped_case != upper_case {
            let case_diff = LicenseEvidence {
                declared: Some(swapped_case.as_str()),
                detected: LicenseDetection::Expression(upper_case.as_str()),
            };
            prop_assert_eq!(case_diff.status(), LicenseEvidenceStatus::Disagree);
        }
    }

    #[test]
    fn correction_error_precedence_matches_validation_order(
        prev_id in arb_ident(),
        supersedes in arb_ident(),
        new_id in arb_ident(),
        prev_rev in arb_ident(),
        new_rev in arb_ident(),
        prev_profile in arb_ident(),
        new_profile in arb_ident(),
        prev_det in arb_detection(),
        new_det in arb_detection(),
        declared in prop::option::of(arb_expr()),
    ) {
        let previous = DetectorAssertion {
            id: prev_id.as_str(),
            artifact_revision: prev_rev.as_str(),
            classifier_profile: prev_profile.as_str(),
            detected: prev_det.as_ref(),
        };
        let correction = DetectorCorrection {
            supersedes: supersedes.as_str(),
            assertion: DetectorAssertion {
                id: new_id.as_str(),
                artifact_revision: new_rev.as_str(),
                classifier_profile: new_profile.as_str(),
                detected: new_det.as_ref(),
            },
        };

        let actual = correction.corrected_evidence(&previous, declared.as_deref());

        let expected = if supersedes != prev_id {
            Err(CorrectionError::WrongPredecessor)
        } else if new_id == prev_id {
            Err(CorrectionError::ReusedId)
        } else if new_rev != prev_rev {
            Err(CorrectionError::DifferentRevision)
        } else if prev_det == OwnedDetection::NotRun || new_det == OwnedDetection::NotRun {
            Err(CorrectionError::DetectionNotRun)
        } else {
            Ok(LicenseEvidence {
                declared: declared.as_deref(),
                detected: new_det.as_ref(),
            })
        };

        prop_assert_eq!(actual, expected);
    }

    #[test]
    fn valid_multi_step_correction_chain_preserves_declared_and_lineage(
        rev in arb_ident(),
        declared in prop::option::of(arb_expr()),
        profiles in prop::collection::vec(arb_ident(), 2..=5),
        detections in prop::collection::vec(arb_non_not_run_detection(), 2..=5),
    ) {
        let steps = profiles.len().min(detections.len());
        let mut current = DetectorAssertion {
            id: "assertion-0",
            artifact_revision: rev.as_str(),
            classifier_profile: profiles[0].as_str(),
            detected: detections[0].as_ref(),
        };
        let ids: Vec<String> = (0..steps).map(|idx| format!("assertion-{idx}")).collect();

        for idx in 1..steps {
            let previous_snapshot = current;
            let next_assertion = DetectorAssertion {
                id: ids[idx].as_str(),
                artifact_revision: rev.as_str(),
                classifier_profile: profiles[idx].as_str(),
                detected: detections[idx].as_ref(),
            };
            let correction = DetectorCorrection {
                supersedes: previous_snapshot.id,
                assertion: next_assertion,
            };

            let result = correction.corrected_evidence(&previous_snapshot, declared.as_deref());
            prop_assert!(result.is_ok());
            if let Ok(evidence) = result {
                prop_assert_eq!(evidence.declared, declared.as_deref());
                prop_assert_eq!(evidence.detected, detections[idx].as_ref());
                prop_assert_eq!(
                    evidence.status(),
                    expected_status(declared.as_deref(), detections[idx].as_ref())
                );
            }
            prop_assert_eq!(previous_snapshot, current);
            current = next_assertion;
        }
    }

    #[test]
    fn correction_is_invariant_to_classifier_profile_and_allows_noop_detection(
        rev in arb_ident(),
        profile_a in arb_ident(),
        profile_b in arb_ident(),
        det in arb_non_not_run_detection(),
        declared in prop::option::of(arb_expr()),
    ) {
        let prev = DetectorAssertion {
            id: "det-a",
            artifact_revision: rev.as_str(),
            classifier_profile: profile_a.as_str(),
            detected: det.as_ref(),
        };
        let corr_same_profile = DetectorCorrection {
            supersedes: "det-a",
            assertion: DetectorAssertion {
                id: "det-b",
                artifact_revision: rev.as_str(),
                classifier_profile: profile_a.as_str(),
                detected: det.as_ref(),
            },
        };
        let corr_diff_profile = DetectorCorrection {
            supersedes: "det-a",
            assertion: DetectorAssertion {
                id: "det-b",
                artifact_revision: rev.as_str(),
                classifier_profile: profile_b.as_str(),
                detected: det.as_ref(),
            },
        };

        let res_same = corr_same_profile.corrected_evidence(&prev, declared.as_deref());
        let res_diff = corr_diff_profile.corrected_evidence(&prev, declared.as_deref());
        prop_assert_eq!(res_same, res_diff);
        prop_assert_eq!(
            res_same,
            Ok(LicenseEvidence {
                declared: declared.as_deref(),
                detected: det.as_ref(),
            })
        );
    }

    #[test]
    fn correction_rejects_not_run_on_either_side_even_with_valid_lineage(
        rev in arb_ident(),
        other_det in arb_detection(),
        declared in prop::option::of(arb_expr()),
    ) {
        let prev_not_run = DetectorAssertion {
            id: "det-prev",
            artifact_revision: rev.as_str(),
            classifier_profile: "scanner/1",
            detected: LicenseDetection::NotRun,
        };
        let corr_from_not_run = DetectorCorrection {
            supersedes: "det-prev",
            assertion: DetectorAssertion {
                id: "det-next",
                artifact_revision: rev.as_str(),
                classifier_profile: "scanner/2",
                detected: other_det.as_ref(),
            },
        };
        prop_assert_eq!(
            corr_from_not_run.corrected_evidence(&prev_not_run, declared.as_deref()),
            Err(CorrectionError::DetectionNotRun)
        );

        let prev_any = DetectorAssertion {
            id: "det-prev",
            artifact_revision: rev.as_str(),
            classifier_profile: "scanner/1",
            detected: other_det.as_ref(),
        };
        let corr_to_not_run = DetectorCorrection {
            supersedes: "det-prev",
            assertion: DetectorAssertion {
                id: "det-next",
                artifact_revision: rev.as_str(),
                classifier_profile: "scanner/2",
                detected: LicenseDetection::NotRun,
            },
        };
        prop_assert_eq!(
            corr_to_not_run.corrected_evidence(&prev_any, declared.as_deref()),
            Err(CorrectionError::DetectionNotRun)
        );
    }
}
