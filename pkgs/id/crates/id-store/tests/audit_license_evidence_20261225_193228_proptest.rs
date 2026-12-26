#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

//! Property-based audit tests for `id_store::license_evidence`.
//!
//! Producer batch: `id-store-audit-license-evidence-20261225-193228-v1` (Refs #4405).

use std::collections::BTreeSet;

use id_store::license_evidence::{
    CorrectionError, DetectorAssertion, DetectorCorrection, LicenseDetection, LicenseEvidence,
    LicenseEvidenceStatus,
};
use proptest::prelude::*;

#[derive(Debug, Clone)]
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
            Self::Expression(s) => LicenseDetection::Expression(s.as_str()),
        }
    }
}

fn arb_expr() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "[A-Za-z0-9.+-]{1,24}",
        "[A-Za-z0-9 .-]{1,24}",
    ]
}

fn arb_detection() -> impl Strategy<Value = OwnedDetection> {
    prop_oneof![
        Just(OwnedDetection::NotRun),
        Just(OwnedDetection::Unknown),
        arb_expr().prop_map(OwnedDetection::Expression),
    ]
}

fn arb_run_detection() -> impl Strategy<Value = OwnedDetection> {
    prop_oneof![
        Just(OwnedDetection::Unknown),
        arb_expr().prop_map(OwnedDetection::Expression),
    ]
}

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,20}"
}

proptest! {
    #[test]
    fn prop_status_exhaustive_partition_and_non_mutation(
        declared in prop::option::of(arb_expr()),
        detected in arb_detection(),
    ) {
        let evidence = LicenseEvidence {
            declared: declared.as_deref(),
            detected: detected.as_ref(),
        };
        let status = evidence.status();

        let expected = match (declared.as_deref(), detected.as_ref()) {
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
        prop_assert_eq!(evidence.detected, detected.as_ref());
        // Deterministic across repeated calls.
        prop_assert_eq!(evidence.status(), status);
    }

    #[test]
    fn prop_agree_iff_exact_byte_equality_not_spdx_equivalence(
        left in "[A-Z][A-Za-z0-9.-]{1,10}",
        right in "[A-Z][A-Za-z0-9.-]{1,10}",
    ) {
        prop_assume!(left != right);

        let exact = LicenseEvidence {
            declared: Some(left.as_str()),
            detected: LicenseDetection::Expression(left.as_str()),
        };
        prop_assert_eq!(exact.status(), LicenseEvidenceStatus::Agree);

        // Whitespace padding is never normalized away.
        let padded = format!(" {left} ");
        let padded_ev = LicenseEvidence {
            declared: Some(left.as_str()),
            detected: LicenseDetection::Expression(padded.as_str()),
        };
        prop_assert_eq!(padded_ev.status(), LicenseEvidenceStatus::Disagree);

        // Case difference is never folded.
        let lower = left.to_ascii_lowercase();
        if lower != left {
            let case_ev = LicenseEvidence {
                declared: Some(left.as_str()),
                detected: LicenseDetection::Expression(lower.as_str()),
            };
            prop_assert_eq!(case_ev.status(), LicenseEvidenceStatus::Disagree);
        }

        // Commutative SPDX OR expression is not treated as equivalent.
        let ab = format!("{left} OR {right}");
        let ba = format!("{right} OR {left}");
        let spdx_ev = LicenseEvidence {
            declared: Some(ab.as_str()),
            detected: LicenseDetection::Expression(ba.as_str()),
        };
        prop_assert_eq!(spdx_ev.status(), LicenseEvidenceStatus::Disagree);
    }

    #[test]
    fn prop_correction_valid_lineage_preserves_declared_and_updates_detected(
        prev_id in arb_id(),
        new_id in arb_id(),
        rev in arb_id(),
        prev_profile in arb_id(),
        new_profile in arb_id(),
        prev_det in arb_run_detection(),
        new_det in arb_run_detection(),
        declared in prop::option::of(arb_expr()),
    ) {
        prop_assume!(prev_id != new_id);

        let previous = DetectorAssertion {
            id: prev_id.as_str(),
            artifact_revision: rev.as_str(),
            classifier_profile: prev_profile.as_str(),
            detected: prev_det.as_ref(),
        };
        let correction = DetectorCorrection {
            supersedes: previous.id,
            assertion: DetectorAssertion {
                id: new_id.as_str(),
                artifact_revision: rev.as_str(),
                classifier_profile: new_profile.as_str(),
                detected: new_det.as_ref(),
            },
        };

        let updated = correction
            .corrected_evidence(&previous, declared.as_deref())
            .expect("valid lineage correction succeeds");

        prop_assert_eq!(updated.declared, declared.as_deref());
        prop_assert_eq!(updated.detected, new_det.as_ref());
        // Previous assertion remains untouched.
        prop_assert_eq!(previous.id, prev_id.as_str());
        prop_assert_eq!(previous.classifier_profile, prev_profile.as_str());
        prop_assert_eq!(previous.detected, prev_det.as_ref());
    }

    #[test]
    fn prop_correction_error_precedence_matrix(
        prev_id in arb_id(),
        other_id in arb_id(),
        rev_a in arb_id(),
        rev_b in arb_id(),
        wrong_pred in any::<bool>(),
        reuse_id in any::<bool>(),
        diff_rev in any::<bool>(),
        prev_not_run in any::<bool>(),
        new_not_run in any::<bool>(),
        declared in prop::option::of(arb_expr()),
    ) {
        prop_assume!(prev_id != other_id);
        prop_assume!(rev_a != rev_b);

        let previous = DetectorAssertion {
            id: prev_id.as_str(),
            artifact_revision: rev_a.as_str(),
            classifier_profile: "scanner/1",
            detected: if prev_not_run {
                LicenseDetection::NotRun
            } else {
                LicenseDetection::Expression("Apache-2.0")
            },
        };
        let correction = DetectorCorrection {
            supersedes: if wrong_pred {
                other_id.as_str()
            } else {
                prev_id.as_str()
            },
            assertion: DetectorAssertion {
                id: if reuse_id {
                    prev_id.as_str()
                } else {
                    other_id.as_str()
                },
                artifact_revision: if diff_rev {
                    rev_b.as_str()
                } else {
                    rev_a.as_str()
                },
                classifier_profile: "scanner/2",
                detected: if new_not_run {
                    LicenseDetection::NotRun
                } else {
                    LicenseDetection::Expression("MIT")
                },
            },
        };

        let result = correction.corrected_evidence(&previous, declared.as_deref());

        if wrong_pred {
            prop_assert_eq!(result, Err(CorrectionError::WrongPredecessor));
        } else if reuse_id {
            prop_assert_eq!(result, Err(CorrectionError::ReusedId));
        } else if diff_rev {
            prop_assert_eq!(result, Err(CorrectionError::DifferentRevision));
        } else if prev_not_run || new_not_run {
            prop_assert_eq!(result, Err(CorrectionError::DetectionNotRun));
        } else {
            prop_assert_eq!(
                result,
                Ok(LicenseEvidence {
                    declared: declared.as_deref(),
                    detected: LicenseDetection::Expression("MIT"),
                })
            );
        }
    }

    #[test]
    fn prop_multi_step_correction_chain_lineage(
        ids in proptest::collection::vec(arb_id(), 2..=6),
        dets in proptest::collection::vec(arb_run_detection(), 2..=6),
        rev in arb_id(),
        declared in prop::option::of(arb_expr()),
    ) {
        // Ensure all IDs in the chain are pairwise distinct.
        let unique: BTreeSet<&String> = ids.iter().collect();
        prop_assume!(unique.len() == ids.len());

        let mut current = DetectorAssertion {
            id: ids[0].as_str(),
            artifact_revision: rev.as_str(),
            classifier_profile: "scanner/0",
            detected: dets[0].as_ref(),
        };

        for (step, next_id) in ids.iter().enumerate().skip(1) {
            let det = &dets[step % dets.len()];
            let next_assertion = DetectorAssertion {
                id: next_id.as_str(),
                artifact_revision: rev.as_str(),
                classifier_profile: "scanner/next",
                detected: det.as_ref(),
            };
            let correction = DetectorCorrection {
                supersedes: current.id,
                assertion: next_assertion,
            };
            let ev = correction
                .corrected_evidence(&current, declared.as_deref())
                .expect("sequential correction succeeds");
            prop_assert_eq!(ev.declared, declared.as_deref());
            prop_assert_eq!(ev.detected, det.as_ref());

            // Self-superseding against the newly advanced assertion fails with ReusedId.
            let reuse = DetectorCorrection {
                supersedes: next_assertion.id,
                assertion: next_assertion,
            };
            prop_assert_eq!(
                reuse.corrected_evidence(&next_assertion, declared.as_deref()),
                Err(CorrectionError::ReusedId)
            );

            current = next_assertion;
        }

        // Skipping back to the root ID as supersedes against the latest assertion fails.
        let stale = DetectorCorrection {
            supersedes: ids[0].as_str(),
            assertion: DetectorAssertion {
                id: "fresh-tail-id",
                artifact_revision: rev.as_str(),
                classifier_profile: "scanner/tail",
                detected: LicenseDetection::Unknown,
            },
        };
        prop_assert_eq!(
            stale.corrected_evidence(&current, declared.as_deref()),
            Err(CorrectionError::WrongPredecessor)
        );
    }

    #[test]
    fn prop_empty_and_utf8_boundary_strings_and_debug_format(
        utf8_expr in "\\PC{0,24}",
    ) {
        let empty_agree = LicenseEvidence {
            declared: Some(""),
            detected: LicenseDetection::Expression(""),
        };
        prop_assert_eq!(empty_agree.status(), LicenseEvidenceStatus::Agree);

        let empty_declared_only = LicenseEvidence {
            declared: Some(""),
            detected: LicenseDetection::NotRun,
        };
        prop_assert_eq!(empty_declared_only.status(), LicenseEvidenceStatus::DeclaredOnly);

        let utf8_ev = LicenseEvidence {
            declared: Some(utf8_expr.as_str()),
            detected: LicenseDetection::Expression(utf8_expr.as_str()),
        };
        prop_assert_eq!(utf8_ev.status(), LicenseEvidenceStatus::Agree);
        let utf8_ev_debug = format!("{utf8_ev:?}");
        prop_assert!(!utf8_ev_debug.is_empty());
        let dn_debug = format!("{:?}", CorrectionError::DetectionNotRun);
        prop_assert!(!dn_debug.is_empty());
    }
}
