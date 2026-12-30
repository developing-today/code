//! Property-based classification, non-mutation, lineage-validation, and
//! error-precedence tests for `id_store::license_evidence`
//! (Refs #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use proptest::prelude::*;

use id_store::license_evidence::{
    CorrectionError, DetectorAssertion, DetectorCorrection, LicenseDetection, LicenseEvidence,
    LicenseEvidenceStatus,
};

fn expr_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("MIT".to_owned()),
        Just("Apache-2.0".to_owned()),
        Just("MIT OR Apache-2.0".to_owned()),
        Just("GPL-3.0-only".to_owned()),
        "[A-Za-z0-9.+ -]{0,24}",
    ]
}

fn id_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._/-]{0,24}"
}

#[derive(Clone, Debug)]
enum OwnedDetection {
    NotRun,
    Unknown,
    Expression(String),
}

impl OwnedDetection {
    fn as_borrowed(&self) -> LicenseDetection<'_> {
        match self {
            Self::NotRun => LicenseDetection::NotRun,
            Self::Unknown => LicenseDetection::Unknown,
            Self::Expression(s) => LicenseDetection::Expression(s.as_str()),
        }
    }
}

fn detection_strategy() -> impl Strategy<Value = OwnedDetection> {
    prop_oneof![
        Just(OwnedDetection::NotRun),
        Just(OwnedDetection::Unknown),
        expr_strategy().prop_map(OwnedDetection::Expression),
    ]
}

fn non_not_run_detection_strategy() -> impl Strategy<Value = OwnedDetection> {
    prop_oneof![
        Just(OwnedDetection::Unknown),
        expr_strategy().prop_map(OwnedDetection::Expression),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn status_exhaustively_partitions_evidence_without_mutating_inputs(
        declared in proptest::option::of(expr_strategy()),
        detected in detection_strategy(),
    ) {
        let evidence = LicenseEvidence {
            declared: declared.as_deref(),
            detected: detected.as_borrowed(),
        };
        let status = evidence.status();

        match (declared.as_deref(), detected.as_borrowed()) {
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

        // Inputs are preserved verbatim.
        prop_assert_eq!(evidence.declared, declared.as_deref());
        prop_assert_eq!(evidence.detected, detected.as_borrowed());
    }

    #[test]
    fn literal_equality_distinguishes_whitespace_and_case_variants(
        expr in "[A-Za-z][A-Za-z0-9.-]{1,16}",
    ) {
        let exact = LicenseEvidence {
            declared: Some(expr.as_str()),
            detected: LicenseDetection::Expression(expr.as_str()),
        };
        prop_assert_eq!(exact.status(), LicenseEvidenceStatus::Agree);

        let padded = format!(" {expr}");
        let padded_ev = LicenseEvidence {
            declared: Some(expr.as_str()),
            detected: LicenseDetection::Expression(padded.as_str()),
        };
        prop_assert_eq!(padded_ev.status(), LicenseEvidenceStatus::Disagree);

        let toggled: String = expr
            .chars()
            .map(|c| {
                if c.is_ascii_lowercase() {
                    c.to_ascii_uppercase()
                } else if c.is_ascii_uppercase() {
                    c.to_ascii_lowercase()
                } else {
                    c
                }
            })
            .collect();
        if toggled != expr {
            let case_ev = LicenseEvidence {
                declared: Some(expr.as_str()),
                detected: LicenseDetection::Expression(toggled.as_str()),
            };
            prop_assert_eq!(case_ev.status(), LicenseEvidenceStatus::Disagree);
        }
    }

    #[test]
    fn valid_correction_updates_detected_and_preserves_declaration(
        old_id in id_strategy(),
        new_id in id_strategy(),
        revision in id_strategy(),
        old_profile in id_strategy(),
        new_profile in id_strategy(),
        old_detected in non_not_run_detection_strategy(),
        new_detected in non_not_run_detection_strategy(),
        declared in proptest::option::of(expr_strategy()),
    ) {
        prop_assume!(old_id != new_id);

        let previous = DetectorAssertion {
            id: old_id.as_str(),
            artifact_revision: revision.as_str(),
            classifier_profile: old_profile.as_str(),
            detected: old_detected.as_borrowed(),
        };
        let correction = DetectorCorrection {
            supersedes: old_id.as_str(),
            assertion: DetectorAssertion {
                id: new_id.as_str(),
                artifact_revision: revision.as_str(),
                classifier_profile: new_profile.as_str(),
                detected: new_detected.as_borrowed(),
            },
        };

        let result = correction.corrected_evidence(&previous, declared.as_deref());
        let expected = Ok(LicenseEvidence {
            declared: declared.as_deref(),
            detected: new_detected.as_borrowed(),
        });
        prop_assert_eq!(result, expected);
        // Previous assertion remains untouched.
        prop_assert_eq!(previous.id, old_id.as_str());
        prop_assert_eq!(previous.detected, old_detected.as_borrowed());
    }

    #[test]
    fn correction_error_precedence_is_deterministic(
        old_id in id_strategy(),
        wrong_sup in id_strategy(),
        other_id in id_strategy(),
        rev_a in id_strategy(),
        rev_b in id_strategy(),
        old_det in detection_strategy(),
        new_det in detection_strategy(),
        declared in proptest::option::of(expr_strategy()),
    ) {
        prop_assume!(wrong_sup != old_id);
        prop_assume!(other_id != old_id);
        prop_assume!(rev_a != rev_b);

        let prev_not_run = DetectorAssertion {
            id: old_id.as_str(),
            artifact_revision: rev_a.as_str(),
            classifier_profile: "scanner/1",
            detected: LicenseDetection::NotRun,
        };

        // 1. WrongPredecessor takes precedence over ReusedId, DifferentRevision, DetectionNotRun.
        let err_wrong_pred = DetectorCorrection {
            supersedes: wrong_sup.as_str(),
            assertion: DetectorAssertion {
                id: old_id.as_str(),
                artifact_revision: rev_b.as_str(),
                classifier_profile: "scanner/2",
                detected: LicenseDetection::NotRun,
            },
        }
        .corrected_evidence(&prev_not_run, declared.as_deref());
        prop_assert_eq!(err_wrong_pred, Err(CorrectionError::WrongPredecessor));

        // 2. ReusedId takes precedence over DifferentRevision and DetectionNotRun.
        let err_reused = DetectorCorrection {
            supersedes: old_id.as_str(),
            assertion: DetectorAssertion {
                id: old_id.as_str(),
                artifact_revision: rev_b.as_str(),
                classifier_profile: "scanner/2",
                detected: LicenseDetection::NotRun,
            },
        }
        .corrected_evidence(&prev_not_run, declared.as_deref());
        prop_assert_eq!(err_reused, Err(CorrectionError::ReusedId));

        // 3. DifferentRevision takes precedence over DetectionNotRun.
        let err_diff_rev = DetectorCorrection {
            supersedes: old_id.as_str(),
            assertion: DetectorAssertion {
                id: other_id.as_str(),
                artifact_revision: rev_b.as_str(),
                classifier_profile: "scanner/2",
                detected: LicenseDetection::NotRun,
            },
        }
        .corrected_evidence(&prev_not_run, declared.as_deref());
        prop_assert_eq!(err_diff_rev, Err(CorrectionError::DifferentRevision));

        // 4. DetectionNotRun triggers whenever either previous or replacement is NotRun.
        if matches!(old_det, OwnedDetection::NotRun) || matches!(new_det, OwnedDetection::NotRun) {
            let prev = DetectorAssertion {
                id: old_id.as_str(),
                artifact_revision: rev_a.as_str(),
                classifier_profile: "scanner/1",
                detected: old_det.as_borrowed(),
            };
            let err_not_run = DetectorCorrection {
                supersedes: old_id.as_str(),
                assertion: DetectorAssertion {
                    id: other_id.as_str(),
                    artifact_revision: rev_a.as_str(),
                    classifier_profile: "scanner/2",
                    detected: new_det.as_borrowed(),
                },
            }
            .corrected_evidence(&prev, declared.as_deref());
            prop_assert_eq!(err_not_run, Err(CorrectionError::DetectionNotRun));
        }
    }

    #[test]
    fn multi_step_correction_chain_converges_to_terminal_detection(
        revision in id_strategy(),
        declared in proptest::option::of(expr_strategy()),
        detections in proptest::collection::vec(non_not_run_detection_strategy(), 2..=8),
    ) {
        let ids: Vec<String> = (0..detections.len()).map(|i| format!("assert-{i}")).collect();
        let mut current = DetectorAssertion {
            id: ids[0].as_str(),
            artifact_revision: revision.as_str(),
            classifier_profile: "scanner/0",
            detected: detections[0].as_borrowed(),
        };

        let mut latest_evidence = LicenseEvidence {
            declared: declared.as_deref(),
            detected: current.detected,
        };

        for idx in 1..detections.len() {
            let next = DetectorAssertion {
                id: ids[idx].as_str(),
                artifact_revision: revision.as_str(),
                classifier_profile: "scanner/next",
                detected: detections[idx].as_borrowed(),
            };
            let correction = DetectorCorrection {
                supersedes: current.id,
                assertion: next,
            };
            latest_evidence = correction
                .corrected_evidence(&current, latest_evidence.declared)
                .unwrap();
            current = next;
        }

        prop_assert_eq!(latest_evidence.declared, declared.as_deref());
        prop_assert_eq!(
            latest_evidence.detected,
            detections.last().unwrap().as_borrowed()
        );
    }
}
