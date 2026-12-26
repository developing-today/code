//! Defensive offline-replay verification tests for `id_store::fork_recovery` (#22190).
//!
//! Covers active vs. frozen chain `event_decision` boundaries, mandatory removal
//! before re-enrolment, refusal of forked-key re-enrolment, idempotency / refusal
//! of duplicate re-enrolment (`AlreadyRecovered`), permanent freeze of the forked
//! chain even after recovery, and strict serde `deny_unknown_fields` decoding.

use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep,
    ReenrolmentError,
};

fn sample_proof(fork_seq: u64) -> ForkProof {
    ForkProof {
        chain_id: "chain-alpha".to_owned(),
        device_key_id: "dev-key-forked-01".to_owned(),
        fork_seq,
        first_head: "head-branch-a".to_owned(),
        second_head: "head-branch-b".to_owned(),
    }
}

#[test]
fn active_and_frozen_chain_event_decision_boundary() {
    let active = ChainState::Active;
    assert!(!active.is_frozen());
    assert_eq!(active.event_decision(0), ApplyDecision::Applied);
    assert_eq!(active.event_decision(u64::MAX), ApplyDecision::Applied);

    let frozen = ChainState::FrozenAtFork {
        proof: sample_proof(42),
    };
    assert!(frozen.is_frozen());
    // Events at or before fork_seq still apply.
    assert_eq!(frozen.event_decision(0), ApplyDecision::Applied);
    assert_eq!(frozen.event_decision(41), ApplyDecision::Applied);
    assert_eq!(frozen.event_decision(42), ApplyDecision::Applied);
    // Events strictly after fork_seq are never applied.
    assert_eq!(
        frozen.event_decision(43),
        ApplyDecision::NotAppliedFrozen { fork_seq: 42 }
    );
    assert_eq!(
        frozen.event_decision(u64::MAX),
        ApplyDecision::NotAppliedFrozen { fork_seq: 42 }
    );
}

#[test]
fn recovery_step_progression_requires_removal_before_reenrolment() {
    let mut rec = ForkRecovery::new("author-alice", sample_proof(7));
    assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);
    assert!(rec.chain_state().is_frozen());

    // Attempting re-enrolment before manager removal fails closed.
    assert_eq!(
        rec.record_reenrolment("dev-key-fresh-02"),
        Err(ReenrolmentError::NotRemoved)
    );
    assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);
    assert!(rec.reenrolment.is_none());

    // Manager records removal -> AwaitingReenrolment.
    rec.record_removal(ManagerRemoval {
        issued_by: "manager-bob".to_owned(),
        reason: "backup restore caused fork at seq 7".to_owned(),
    });
    assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);

    // Re-enrolment under a fresh device key completes recovery.
    assert_eq!(rec.record_reenrolment("dev-key-fresh-02"), Ok(()));
    assert_eq!(rec.step(), RecoveryStep::Recovered);
    assert_eq!(
        rec.reenrolment
            .as_ref()
            .map(|r| r.new_device_key_id.as_str()),
        Some("dev-key-fresh-02")
    );
}

#[test]
fn forked_key_reenrolment_refused_preserving_awaiting_state() {
    let mut rec = ForkRecovery::new("author-alice", sample_proof(10));
    rec.record_removal(ManagerRemoval {
        issued_by: "manager-bob".to_owned(),
        reason: "fork detected".to_owned(),
    });

    // Offering the forked key itself must be refused.
    assert_eq!(
        rec.record_reenrolment("dev-key-forked-01"),
        Err(ReenrolmentError::ForkedKey)
    );
    assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);
    assert!(rec.reenrolment.is_none());

    // Subsequent re-enrolment with a genuinely new key succeeds.
    assert_eq!(rec.record_reenrolment("dev-key-new-99"), Ok(()));
    assert_eq!(rec.step(), RecoveryStep::Recovered);
}

#[test]
fn second_reenrolment_refused_with_already_recovered() {
    let mut rec = ForkRecovery::new("author-alice", sample_proof(3));
    rec.record_removal(ManagerRemoval {
        issued_by: "manager-bob".to_owned(),
        reason: "copied key".to_owned(),
    });
    rec.record_reenrolment("dev-key-new-01")
        .expect("initial recovery succeeds");

    // Any subsequent re-enrolment attempt fails with AlreadyRecovered.
    assert_eq!(
        rec.record_reenrolment("dev-key-new-02"),
        Err(ReenrolmentError::AlreadyRecovered)
    );
    assert_eq!(
        rec.record_reenrolment("dev-key-forked-01"),
        Err(ReenrolmentError::AlreadyRecovered)
    );
    assert_eq!(
        rec.reenrolment
            .as_ref()
            .map(|r| r.new_device_key_id.as_str()),
        Some("dev-key-new-01")
    );
}

#[test]
fn chain_remains_frozen_after_full_recovery() {
    let mut rec = ForkRecovery::new("author-alice", sample_proof(0));
    rec.record_removal(ManagerRemoval {
        issued_by: "manager-bob".to_owned(),
        reason: "genesis fork".to_owned(),
    });
    rec.record_reenrolment("dev-key-new-03")
        .expect("recovery succeeds");
    assert_eq!(rec.step(), RecoveryStep::Recovered);

    // The old forked chain remains permanently frozen at fork_seq == 0.
    let state = rec.chain_state();
    assert!(state.is_frozen());
    assert_eq!(state.event_decision(0), ApplyDecision::Applied);
    assert_eq!(
        state.event_decision(1),
        ApplyDecision::NotAppliedFrozen { fork_seq: 0 }
    );
}

#[test]
fn serde_round_trip_and_deny_unknown_fields_on_recovery_types() {
    let mut rec = ForkRecovery::new("author-alice", sample_proof(15));
    rec.record_removal(ManagerRemoval {
        issued_by: "manager-bob".to_owned(),
        reason: "fork".to_owned(),
    });
    rec.record_reenrolment("dev-key-new-15")
        .expect("reenrol succeeds");

    let json = serde_json::to_vec(&rec).expect("serialize ForkRecovery");
    let decoded: ForkRecovery = serde_json::from_slice(&json).expect("deserialize ForkRecovery");
    assert_eq!(decoded, rec);

    // Unknown field injected into ForkRecovery must be rejected.
    let mut val = serde_json::to_value(&rec).expect("to_value");
    val.as_object_mut()
        .expect("object")
        .insert("bypass_freeze".to_owned(), serde_json::json!(true));
    let bad_json = serde_json::to_vec(&val).expect("to_vec");
    assert!(serde_json::from_slice::<ForkRecovery>(&bad_json).is_err());

    // Unknown field injected into ForkProof must also be rejected.
    let mut proof_val = serde_json::to_value(&rec.proof).expect("to_value");
    proof_val
        .as_object_mut()
        .expect("object")
        .insert("extra".to_owned(), serde_json::json!("bad"));
    let bad_proof = serde_json::to_vec(&proof_val).expect("to_vec");
    assert!(serde_json::from_slice::<ForkProof>(&bad_proof).is_err());
}
