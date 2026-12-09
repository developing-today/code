#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_queue::work::contracts::{
    COMMAND_SCHEMA_VERSION, DIGEST_DOMAINS, Outcome, RESULT_SCHEMA_VERSION, ReasonCode,
    canonical_json, cmp_canonical_decimal, is_canonical_decimal, is_digest_string,
};
use fleet_queue::work::lifecycle::{QueueState, WorkflowState, is_valid_transition};
use serde_json::json;
use std::cmp::Ordering;

#[test]
fn work_contracts_decimal_and_canonical_json() {
    assert!(!COMMAND_SCHEMA_VERSION.is_empty());
    assert!(!RESULT_SCHEMA_VERSION.is_empty());
    assert_eq!(DIGEST_DOMAINS.len(), 3);

    assert!(is_canonical_decimal("0"));
    assert!(is_canonical_decimal("42"));
    assert!(!is_canonical_decimal("01"));
    assert!(!is_canonical_decimal(""));

    assert_eq!(cmp_canonical_decimal("9", "10"), Ordering::Less);
    assert_eq!(cmp_canonical_decimal("10", "10"), Ordering::Equal);

    let c1 = canonical_json(&json!({"z": 1, "a": 2})).unwrap();
    let c2 = canonical_json(&json!({"a": 2, "z": 1})).unwrap();
    assert_eq!(c1, c2);

    assert!(!is_digest_string("not-a-digest"));
    assert_eq!(Outcome::parse("accepted").unwrap().as_str(), "accepted");
    assert_eq!(ReasonCode::ALL.len(), 15);
}

#[test]
fn work_lifecycle_states_round_trip() {
    for qs in QueueState::ALL {
        assert_eq!(QueueState::from_stored(qs.as_str()), Some(qs));
    }
    assert!(QueueState::from_stored("unknown-state").is_none());

    for ws in WorkflowState::ALL {
        assert!(!ws.as_str().is_empty());
    }
    // Self-transitions are never listed in TRANSITIONS unless explicitly allowed.
    let _ = is_valid_transition(WorkflowState::ALL[0], WorkflowState::ALL[1]);
}
