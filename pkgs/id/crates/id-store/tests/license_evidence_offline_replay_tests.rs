//! Defensive offline-replay verification tests for `id_store::license_evidence`.
//!
//! Pins the 7-state classification matrix, byte-exact non-SPDX equality,
//! deterministic `CorrectionError` precedence, `NotRun` vs `Unknown` transition
//! rules, multi-step chain replay, and current single-step validation boundaries
//! (`Refs #4405`, `Refs #3447`).

use id_store::license_evidence::{
    CorrectionError, DetectorAssertion, DetectorCorrection, LicenseDetection, LicenseEvidence,
    LicenseEvidenceStatus,
};

const BASE_ASSERTION: DetectorAssertion<'static> = DetectorAssertion {
    id: "assert-1",
    artifact_revision: "rev-sha256-aaa",
    classifier_profile: "scanner/v1",
    detected: LicenseDetection::Expression("Apache-2.0"),
};

#[test]
fn offline_replay_status_matrix_exhaustive() {
    use LicenseDetection::{Expression, NotRun, Unknown};
    use LicenseEvidenceStatus as Status;

    let cases = [
        (None, NotRun, Status::Unobserved),
        (Some("MIT"), NotRun, Status::DeclaredOnly),
        (None, Unknown, Status::Unknown),
        (Some("MIT"), Unknown, Status::DeclaredWithUnknownDetection),
        (None, Expression("MIT"), Status::DetectedOnly),
        (Some("MIT"), Expression("MIT"), Status::Agree),
        (Some("MIT"), Expression("Apache-2.0"), Status::Disagree),
    ];

    for (declared, detected, expected) in cases {
        let evidence = LicenseEvidence { declared, detected };
        assert_eq!(evidence.status(), expected);
    }
}

#[test]
fn offline_replay_byte_exact_comparison_is_not_spdx_normalized() {
    let cases = [
        ("MIT", "mit"),
        ("MIT", "MIT "),
        ("MIT", " MIT"),
        ("MIT OR Apache-2.0", "Apache-2.0 OR MIT"),
        ("Apache-2.0", "Apache-2.0 WITH LLVM-exception"),
    ];

    for (declared, detected) in cases {
        let evidence = LicenseEvidence {
            declared: Some(declared),
            detected: LicenseDetection::Expression(detected),
        };
        assert_eq!(evidence.status(), LicenseEvidenceStatus::Disagree);
    }
}

#[test]
fn offline_replay_correction_error_precedence_order() {
    // 1. WrongPredecessor takes precedence over ReusedId, DifferentRevision, and DetectionNotRun.
    let all_bad = DetectorCorrection {
        supersedes: "wrong-predecessor",
        assertion: DetectorAssertion {
            id: BASE_ASSERTION.id,
            artifact_revision: "rev-sha256-bbb",
            classifier_profile: "scanner/v2",
            detected: LicenseDetection::NotRun,
        },
    };
    assert_eq!(
        all_bad.corrected_evidence(&BASE_ASSERTION, Some("MIT")),
        Err(CorrectionError::WrongPredecessor)
    );

    // 2. ReusedId takes precedence over DifferentRevision and DetectionNotRun.
    let reused_and_more = DetectorCorrection {
        supersedes: BASE_ASSERTION.id,
        assertion: DetectorAssertion {
            id: BASE_ASSERTION.id,
            artifact_revision: "rev-sha256-bbb",
            classifier_profile: "scanner/v2",
            detected: LicenseDetection::NotRun,
        },
    };
    assert_eq!(
        reused_and_more.corrected_evidence(&BASE_ASSERTION, Some("MIT")),
        Err(CorrectionError::ReusedId)
    );

    // 3. DifferentRevision takes precedence over DetectionNotRun.
    let diff_rev_and_not_run = DetectorCorrection {
        supersedes: BASE_ASSERTION.id,
        assertion: DetectorAssertion {
            id: "assert-2",
            artifact_revision: "rev-sha256-bbb",
            classifier_profile: "scanner/v2",
            detected: LicenseDetection::NotRun,
        },
    };
    assert_eq!(
        diff_rev_and_not_run.corrected_evidence(&BASE_ASSERTION, Some("MIT")),
        Err(CorrectionError::DifferentRevision)
    );

    // 4. DetectionNotRun triggers when previous.detected == NotRun as well as when new == NotRun.
    let previous_not_run = DetectorAssertion {
        detected: LicenseDetection::NotRun,
        ..BASE_ASSERTION
    };
    let valid_replacement = DetectorCorrection {
        supersedes: previous_not_run.id,
        assertion: DetectorAssertion {
            id: "assert-2",
            detected: LicenseDetection::Expression("MIT"),
            ..BASE_ASSERTION
        },
    };
    assert_eq!(
        valid_replacement.corrected_evidence(&previous_not_run, Some("MIT")),
        Err(CorrectionError::DetectionNotRun)
    );
}

#[test]
fn offline_replay_correction_accepts_unknown_on_either_side_and_preserves_none_declaration() {
    let prev_unknown = DetectorAssertion {
        id: "assert-unknown-1",
        detected: LicenseDetection::Unknown,
        ..BASE_ASSERTION
    };
    let to_expression = DetectorCorrection {
        supersedes: prev_unknown.id,
        assertion: DetectorAssertion {
            id: "assert-expr-2",
            detected: LicenseDetection::Expression("MIT"),
            ..BASE_ASSERTION
        },
    };
    let resolved = to_expression.corrected_evidence(&prev_unknown, None);
    assert_eq!(
        resolved,
        Ok(LicenseEvidence {
            declared: None,
            detected: LicenseDetection::Expression("MIT"),
        })
    );
    if let Ok(ev) = resolved {
        assert_eq!(ev.status(), LicenseEvidenceStatus::DetectedOnly);
    }

    let to_unknown = DetectorCorrection {
        supersedes: BASE_ASSERTION.id,
        assertion: DetectorAssertion {
            id: "assert-unknown-2",
            detected: LicenseDetection::Unknown,
            ..BASE_ASSERTION
        },
    };
    let downgraded = to_unknown.corrected_evidence(&BASE_ASSERTION, Some("Apache-2.0"));
    assert_eq!(
        downgraded,
        Ok(LicenseEvidence {
            declared: Some("Apache-2.0"),
            detected: LicenseDetection::Unknown,
        })
    );
    if let Ok(ev) = downgraded {
        assert_eq!(
            ev.status(),
            LicenseEvidenceStatus::DeclaredWithUnknownDetection
        );
    }
}

#[test]
fn offline_replay_multi_step_chain_advances_deterministically() {
    let step2 = DetectorAssertion {
        id: "assert-2",
        classifier_profile: "scanner/v2",
        detected: LicenseDetection::Unknown,
        ..BASE_ASSERTION
    };
    let step3 = DetectorAssertion {
        id: "assert-3",
        classifier_profile: "scanner/v3",
        detected: LicenseDetection::Expression("MIT"),
        ..BASE_ASSERTION
    };

    let c12 = DetectorCorrection {
        supersedes: BASE_ASSERTION.id,
        assertion: step2,
    };
    let c23 = DetectorCorrection {
        supersedes: step2.id,
        assertion: step3,
    };

    let ev2 = c12.corrected_evidence(&BASE_ASSERTION, Some("MIT"));
    assert_eq!(
        ev2,
        Ok(LicenseEvidence {
            declared: Some("MIT"),
            detected: LicenseDetection::Unknown,
        })
    );
    let ev3 = c23.corrected_evidence(&step2, Some("MIT"));
    assert_eq!(
        ev3,
        Ok(LicenseEvidence {
            declared: Some("MIT"),
            detected: LicenseDetection::Expression("MIT"),
        })
    );
    if let Ok(ev) = ev3 {
        assert_eq!(ev.status(), LicenseEvidenceStatus::Agree);
    }
    // Original assertion remains untouched.
    assert_eq!(BASE_ASSERTION.id, "assert-1");
    assert_eq!(
        BASE_ASSERTION.detected,
        LicenseDetection::Expression("Apache-2.0")
    );
}

#[test]
fn offline_replay_pins_two_step_id_reuse_cycle_and_competing_fork_boundary() {
    // Pins single-step model boundary: corrected_evidence checks only immediate
    // predecessor identity, so a two-step rollback cycle (A -> B -> A) and
    // competing forks (A -> B, A -> C) each pass local validation; callers must
    // enforce global visited-ID and fork-resolution rules during replay.
    let step_b = DetectorAssertion {
        id: "assert-b",
        detected: LicenseDetection::Expression("MIT"),
        ..BASE_ASSERTION
    };
    let step_c = DetectorAssertion {
        id: "assert-c",
        detected: LicenseDetection::Expression("BSD-3-Clause"),
        ..BASE_ASSERTION
    };

    let fork_b = DetectorCorrection {
        supersedes: BASE_ASSERTION.id,
        assertion: step_b,
    };
    let fork_c = DetectorCorrection {
        supersedes: BASE_ASSERTION.id,
        assertion: step_c,
    };
    let rollback_to_a = DetectorCorrection {
        supersedes: step_b.id,
        assertion: BASE_ASSERTION,
    };

    assert!(
        fork_b
            .corrected_evidence(&BASE_ASSERTION, Some("MIT"))
            .is_ok()
    );
    assert!(
        fork_c
            .corrected_evidence(&BASE_ASSERTION, Some("MIT"))
            .is_ok()
    );
    assert_eq!(
        rollback_to_a.corrected_evidence(&step_b, Some("MIT")),
        Ok(LicenseEvidence {
            declared: Some("MIT"),
            detected: LicenseDetection::Expression("Apache-2.0"),
        })
    );
}

#[test]
fn offline_replay_pins_unvalidated_empty_identifiers_and_empty_expressions() {
    // Pins current contract boundary: empty strings are not rejected for id,
    // artifact_revision, classifier_profile, or Expression/declared values.
    let empty_prev = DetectorAssertion {
        id: "non-empty-prev",
        artifact_revision: "",
        classifier_profile: "",
        detected: LicenseDetection::Expression(""),
    };
    let empty_next = DetectorCorrection {
        supersedes: empty_prev.id,
        assertion: DetectorAssertion {
            id: "",
            artifact_revision: "",
            classifier_profile: "",
            detected: LicenseDetection::Expression(""),
        },
    };

    let res = empty_next.corrected_evidence(&empty_prev, Some(""));
    assert_eq!(
        res,
        Ok(LicenseEvidence {
            declared: Some(""),
            detected: LicenseDetection::Expression(""),
        })
    );
    if let Ok(ev) = res {
        assert_eq!(ev.status(), LicenseEvidenceStatus::Agree);
    }
}

#[test]
fn offline_replay_same_classifier_profile_and_idempotent_expression_correction() {
    let same_profile_same_expr = DetectorCorrection {
        supersedes: BASE_ASSERTION.id,
        assertion: DetectorAssertion {
            id: "assert-1-reemit",
            ..BASE_ASSERTION
        },
    };
    let res = same_profile_same_expr.corrected_evidence(&BASE_ASSERTION, Some("Apache-2.0"));
    assert_eq!(
        res,
        Ok(LicenseEvidence {
            declared: Some("Apache-2.0"),
            detected: LicenseDetection::Expression("Apache-2.0"),
        })
    );
    if let Ok(ev) = res {
        assert_eq!(ev.status(), LicenseEvidenceStatus::Agree);
    }
}
