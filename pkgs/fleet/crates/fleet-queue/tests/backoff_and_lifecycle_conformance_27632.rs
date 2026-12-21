//! Bounded backoff retry-classification and 8×8 workflow lifecycle transition
//! conformance vectors for `fleet-queue` (Refs #27632, #27622, #20785).
//!
//! Written source contracts:
//! - `pkgs/fleet/crates/fleet-queue/src/backoff.rs`
//! - `pkgs/fleet/crates/fleet-queue/src/work/lifecycle.rs`

use fleet_queue::backoff::{BASE_MS, CAP_MS, MAX_ATTEMPTS, delay, is_retryable, nominal_delay};
use fleet_queue::work::lifecycle::{QueueState, TRANSITIONS, WorkflowState, is_valid_transition};
use std::time::Duration;

#[test]
fn backoff_retryability_truth_table_covers_code_field_edge_cases() {
    let cases = [
        // Retryable exact code matches
        (r#"HTTP 500: {"code":"57014","message":"timeout"}"#, true),
        (
            r#"HTTP 503: {"code": "PGRST002", "message": "schema"}"#,
            true,
        ),
        // Skip malformed earlier candidate and honor later valid code
        (r#"{"code": 123, "code":"57014"}"#, true),
        (r#"{"code" "missing_colon", "code":"PGRST002"}"#, true),
        // Non-retryable exact codes & prefix/suffix traps
        (r#"{"code":"570140"}"#, false),
        (r#"{"code":"057014"}"#, false),
        (r#"{"code":"pgrst002"}"#, false),
        (r#"{"code":"PGRST102"}"#, false),
        (r#"{"code":"P0001","message":"task 57014 failed"}"#, false),
        (r#"{"code":"42501","detail":"PGRST002"}"#, false),
        // No well-formed code field
        ("statement cancelled 57014", false),
        (r#"{"message":"PGRST002"}"#, false),
        ("", false),
    ];
    for (input, expected) in cases {
        assert_eq!(
            is_retryable(input),
            expected,
            "is_retryable({input:?}) expected {expected}"
        );
    }
}

#[test]
fn backoff_delay_bounds_and_unit_clamping_matrix() {
    let expected_nominal = [500u64, 1_000, 2_000, 4_000, 8_000, 16_000, 20_000, 20_000];
    assert_eq!(BASE_MS, 500);
    assert_eq!(CAP_MS, 20_000);
    assert_eq!(MAX_ATTEMPTS, 6);

    for (attempt, &ms) in expected_nominal.iter().enumerate() {
        let nom = nominal_delay(attempt as u32);
        assert_eq!(nom, Duration::from_millis(ms), "attempt={attempt}");
        // Out-of-range jitter inputs must clamp cleanly to [0, nominal]
        assert_eq!(delay(attempt as u32, -1.5), Duration::ZERO);
        assert_eq!(delay(attempt as u32, 0.0), Duration::ZERO);
        assert_eq!(delay(attempt as u32, 0.5), Duration::from_millis(ms / 2));
        assert_eq!(delay(attempt as u32, 1.0), nom);
        assert_eq!(delay(attempt as u32, 2.5), nom);
    }
}

#[test]
fn workflow_lifecycle_full_8x8_transition_matrix_conformance() {
    let allowed: &[(WorkflowState, WorkflowState)] = &[
        (WorkflowState::Open, WorkflowState::Active),
        (WorkflowState::Open, WorkflowState::Blocked),
        (WorkflowState::Open, WorkflowState::Cancelled),
        (WorkflowState::Open, WorkflowState::Failed),
        (WorkflowState::Active, WorkflowState::Parked),
        (WorkflowState::Active, WorkflowState::Blocked),
        (WorkflowState::Active, WorkflowState::Completing),
        (WorkflowState::Active, WorkflowState::Cancelled),
        (WorkflowState::Active, WorkflowState::Failed),
        (WorkflowState::Parked, WorkflowState::Active),
        (WorkflowState::Parked, WorkflowState::Cancelled),
        (WorkflowState::Parked, WorkflowState::Failed),
        (WorkflowState::Blocked, WorkflowState::Open),
        (WorkflowState::Blocked, WorkflowState::Active),
        (WorkflowState::Blocked, WorkflowState::Cancelled),
        (WorkflowState::Blocked, WorkflowState::Failed),
        (WorkflowState::Completing, WorkflowState::Completed),
        (WorkflowState::Completing, WorkflowState::Cancelled),
        (WorkflowState::Completing, WorkflowState::Failed),
    ];

    assert_eq!(TRANSITIONS.len(), allowed.len());
    for &from in &WorkflowState::ALL {
        for &to in &WorkflowState::ALL {
            let expected = allowed.contains(&(from, to));
            assert_eq!(
                is_valid_transition(from, to),
                expected,
                "transition {from:?} -> {to:?} expected {expected}"
            );
            // Terminal states must have zero outgoing edges
            if from.is_terminal() {
                assert!(
                    !is_valid_transition(from, to),
                    "terminal state {from:?} must not transition to {to:?}"
                );
            }
            // No self-loops anywhere in the contract
            if from == to {
                assert!(!is_valid_transition(from, to), "self-loop on {from:?}");
            }
        }
    }
}

#[test]
fn queue_state_rejects_unratified_and_case_drifted_spellings() {
    for bad in [
        "in_progress",
        "QUEUED",
        "Claimed",
        "completed",
        "pending",
        "",
    ] {
        assert_eq!(
            QueueState::from_stored(bad),
            None,
            "unratified spelling {bad:?} must not parse"
        );
    }
}
