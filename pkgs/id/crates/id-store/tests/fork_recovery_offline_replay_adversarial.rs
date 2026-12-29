//! Defensive offline-replay integration tests for `id_store::fork_recovery`.
//!
//! Covers sequence-boundary freeze behavior at `0`, midpoint, and `u64::MAX`,
//! permanent freeze of the forked chain even after recovery completes,
//! re-enrolment error precedence (`NotRemoved` -> `ForkedKey` -> `AlreadyRecovered`),
//! non-escalation of tampered/inconsistent deserialized records lacking a removal,
//! and strict serde field validation across nested structures.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep,
    ReenrolmentError,
};

fn sample_proof(fork_seq: u64) -> ForkProof {
    ForkProof {
        chain_id: "chain-alpha".to_owned(),
        device_key_id: "device-key-forked".to_owned(),
        fork_seq,
        first_head: "head-branch-1".to_owned(),
        second_head: "head-branch-2".to_owned(),
    }
}

fn sample_removal() -> ManagerRemoval {
    ManagerRemoval {
        issued_by: "manager-primary".to_owned(),
        reason: "fork detected during offline replay sync".to_owned(),
    }
}

#[test]
fn offline_replay_frozen_chain_boundary_at_zero_midpoint_and_max_seq() {
    let active = ChainState::Active;
    assert!(!active.is_frozen());
    assert_eq!(active.event_decision(0), ApplyDecision::Applied);
    assert_eq!(active.event_decision(42), ApplyDecision::Applied);
    assert_eq!(active.event_decision(u64::MAX), ApplyDecision::Applied);

    let frozen_zero = ChainState::FrozenAtFork {
        proof: sample_proof(0),
    };
    assert!(frozen_zero.is_frozen());
    assert_eq!(frozen_zero.event_decision(0), ApplyDecision::Applied);
    assert_eq!(
        frozen_zero.event_decision(1),
        ApplyDecision::NotAppliedFrozen { fork_seq: 0 }
    );
    assert_eq!(
        frozen_zero.event_decision(u64::MAX),
        ApplyDecision::NotAppliedFrozen { fork_seq: 0 }
    );

    let frozen_mid = ChainState::FrozenAtFork {
        proof: sample_proof(42),
    };
    assert_eq!(frozen_mid.event_decision(41), ApplyDecision::Applied);
    assert_eq!(frozen_mid.event_decision(42), ApplyDecision::Applied);
    assert_eq!(
        frozen_mid.event_decision(43),
        ApplyDecision::NotAppliedFrozen { fork_seq: 42 }
    );

    let frozen_max = ChainState::FrozenAtFork {
        proof: sample_proof(u64::MAX),
    };
    assert!(frozen_max.is_frozen());
    assert_eq!(frozen_max.event_decision(u64::MAX), ApplyDecision::Applied);
}

#[test]
fn offline_replay_recovery_completion_never_unfreezes_original_forked_chain() {
    let mut recovery = ForkRecovery::new("author-1", sample_proof(19));
    recovery.record_removal(sample_removal());
    recovery
        .record_reenrolment("device-key-fresh")
        .expect("re-enrolment under a fresh key after removal should succeed");
    assert_eq!(recovery.step(), RecoveryStep::Recovered);

    // Completing recovery under a new key must never unfreeze the original forked chain.
    let state = recovery.chain_state();
    assert!(state.is_frozen());
    assert_eq!(state.event_decision(19), ApplyDecision::Applied);
    assert_eq!(
        state.event_decision(20),
        ApplyDecision::NotAppliedFrozen { fork_seq: 19 }
    );
}

#[test]
fn offline_replay_reenrolment_error_precedence_and_forked_key_refusal() {
    let mut recovery = ForkRecovery::new("author-2", sample_proof(10));

    // Before removal: both forked and fresh keys fail with NotRemoved.
    assert_eq!(
        recovery.record_reenrolment("device-key-forked"),
        Err(ReenrolmentError::NotRemoved)
    );
    assert_eq!(
        recovery.record_reenrolment("device-key-fresh"),
        Err(ReenrolmentError::NotRemoved)
    );
    assert_eq!(recovery.step(), RecoveryStep::AwaitingRemoval);

    // After removal: forked key is rejected with ForkedKey without advancing step.
    recovery.record_removal(sample_removal());
    assert_eq!(recovery.step(), RecoveryStep::AwaitingReenrolment);
    assert_eq!(
        recovery.record_reenrolment("device-key-forked"),
        Err(ReenrolmentError::ForkedKey)
    );
    assert_eq!(recovery.step(), RecoveryStep::AwaitingReenrolment);

    // Fresh key completes recovery.
    assert_eq!(recovery.record_reenrolment("device-key-fresh"), Ok(()));
    assert_eq!(recovery.step(), RecoveryStep::Recovered);

    // Once recovered: AlreadyRecovered takes precedence over ForkedKey.
    assert_eq!(
        recovery.record_reenrolment("device-key-forked"),
        Err(ReenrolmentError::AlreadyRecovered)
    );
    assert_eq!(
        recovery.record_reenrolment("device-key-another"),
        Err(ReenrolmentError::AlreadyRecovered)
    );
}

#[test]
fn offline_replay_inconsistent_deserialized_record_without_removal_never_reports_recovered() {
    let tampered_json = serde_json::json!({
        "author": "author-3",
        "proof": sample_proof(5),
        "reenrolment": {
            "new_device_key_id": "device-key-fresh"
        }
    });

    let mut recovery: ForkRecovery = serde_json::from_value(tampered_json)
        .expect("current schema deserializes record with omitted removal");
    // Missing removal must never be interpreted as Recovered.
    assert_eq!(recovery.step(), RecoveryStep::AwaitingRemoval);
    assert!(recovery.chain_state().is_frozen());
    assert_eq!(
        recovery.record_reenrolment("device-key-second"),
        Err(ReenrolmentError::AlreadyRecovered)
    );
}

#[test]
fn offline_replay_serde_omits_none_fields_and_rejects_missing_or_nested_unknown_fields() {
    let fresh = ForkRecovery::new("author-4", sample_proof(12));
    let fresh_val = serde_json::to_value(&fresh).expect("fresh recovery should serialize");
    let fresh_obj = fresh_val
        .as_object()
        .expect("serialized recovery should be a JSON object");
    assert!(!fresh_obj.contains_key("removal"));
    assert!(!fresh_obj.contains_key("reenrolment"));

    let round_trip: ForkRecovery =
        serde_json::from_value(fresh_val).expect("fresh recovery should deserialize");
    assert_eq!(round_trip, fresh);

    // Missing required fields must fail closed.
    let missing_fork_seq = serde_json::json!({
        "chain_id": "chain-alpha",
        "device_key_id": "device-key-forked",
        "first_head": "head-1",
        "second_head": "head-2"
    });
    assert!(serde_json::from_value::<ForkProof>(missing_fork_seq).is_err());

    let missing_author = serde_json::json!({
        "proof": sample_proof(12)
    });
    assert!(serde_json::from_value::<ForkRecovery>(missing_author).is_err());

    // Unknown nested fields inside proof, removal, or reenrolment must fail closed.
    let nested_unknown_proof = serde_json::json!({
        "author": "author-4",
        "proof": {
            "chain_id": "chain-alpha",
            "device_key_id": "device-key-forked",
            "fork_seq": 12,
            "first_head": "head-1",
            "second_head": "head-2",
            "unexpected": true
        }
    });
    assert!(serde_json::from_value::<ForkRecovery>(nested_unknown_proof).is_err());

    let nested_unknown_removal = serde_json::json!({
        "author": "author-4",
        "proof": sample_proof(12),
        "removal": {
            "issued_by": "manager-primary",
            "reason": "fork",
            "extra": 1
        }
    });
    assert!(serde_json::from_value::<ForkRecovery>(nested_unknown_removal).is_err());

    let nested_unknown_reenrolment = serde_json::json!({
        "author": "author-4",
        "proof": sample_proof(12),
        "removal": sample_removal(),
        "reenrolment": {
            "new_device_key_id": "device-key-fresh",
            "extra": "disallowed"
        }
    });
    assert!(serde_json::from_value::<ForkRecovery>(nested_unknown_reenrolment).is_err());
}
