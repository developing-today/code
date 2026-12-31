//! Offline-replay verification and state-machine boundary tests for
//! [`id_store::fork_recovery`] (Refs #22190, #4405).
//!
//! Covers `fork_seq` extreme boundaries (`0` and `u64::MAX`), `serde`
//! `skip_serializing_if` wire layout across all 3 `RecoveryStep` transitions,
//! `ReenrolmentError` precedence, and pinning the deserialization invariant
//! bypass, `record_removal` overwrite, and exact-string key-aliasing gaps
//! documented in `EXPOSITION.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep, Reenrolment,
    ReenrolmentError,
};

fn proof_at(fork_seq: u64) -> ForkProof {
    ForkProof {
        chain_id: String::from("chain-offline-1"),
        device_key_id: String::from("device-key-old"),
        fork_seq,
        first_head: String::from("head-branch-a"),
        second_head: String::from("head-branch-b"),
    }
}

fn removal(by: &str, reason: &str) -> ManagerRemoval {
    ManagerRemoval {
        issued_by: String::from(by),
        reason: String::from(reason),
    }
}

/// Extreme `fork_seq` boundaries (`0` and `u64::MAX`) must evaluate without
/// arithmetic overflow and enforce the `seq <= fork_seq` rule consistently.
#[test]
fn fork_seq_zero_and_u64_max_boundary_event_decisions() {
    let frozen_zero = ChainState::FrozenAtFork { proof: proof_at(0) };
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

    let frozen_max = ChainState::FrozenAtFork {
        proof: proof_at(u64::MAX),
    };
    assert!(frozen_max.is_frozen());
    assert_eq!(frozen_max.event_decision(0), ApplyDecision::Applied);
    assert_eq!(frozen_max.event_decision(u64::MAX), ApplyDecision::Applied);
}

/// `ForkRecovery` omits `None` optional fields during JSON serialization and
/// round-trips cleanly at every `RecoveryStep`.
#[test]
fn serde_omits_none_fields_and_round_trips_every_recovery_step() {
    let mut rec = ForkRecovery::new("alice", proof_at(12));
    let json_awaiting = serde_json::to_string(&rec).unwrap();
    assert!(!json_awaiting.contains("\"removal\""));
    assert!(!json_awaiting.contains("\"reenrolment\""));
    let back_awaiting: ForkRecovery = serde_json::from_str(&json_awaiting).unwrap();
    assert_eq!(back_awaiting, rec);
    assert_eq!(back_awaiting.step(), RecoveryStep::AwaitingRemoval);

    rec.record_removal(removal("mgr-1", "fork at seq 12"));
    let json_removed = serde_json::to_string(&rec).unwrap();
    assert!(json_removed.contains("\"removal\""));
    assert!(!json_removed.contains("\"reenrolment\""));
    let back_removed: ForkRecovery = serde_json::from_str(&json_removed).unwrap();
    assert_eq!(back_removed, rec);
    assert_eq!(back_removed.step(), RecoveryStep::AwaitingReenrolment);

    rec.record_reenrolment("device-key-new").unwrap();
    let json_done = serde_json::to_string(&rec).unwrap();
    assert!(json_done.contains("\"removal\""));
    assert!(json_done.contains("\"reenrolment\""));
    let back_done: ForkRecovery = serde_json::from_str(&json_done).unwrap();
    assert_eq!(back_done, rec);
    assert_eq!(back_done.step(), RecoveryStep::Recovered);
}

/// Pins the current serde deserialization invariant gap: a persisted record
/// with `removal: None` and `reenrolment: Some(...)` deserializes cleanly,
/// reports `AwaitingRemoval`, yet rejects `record_reenrolment` with
/// `AlreadyRecovered` even after a manager records removal.
#[test]
fn deserializing_orphaned_reenrolment_without_removal_wedges_recovery_pinning_gap() {
    let malformed = serde_json::json!({
        "author": "alice",
        "proof": proof_at(5),
        "reenrolment": Reenrolment {
            new_device_key_id: String::from("orphan-key"),
        },
    });
    let mut rec: ForkRecovery = serde_json::from_value(malformed).unwrap();
    assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);
    assert_eq!(
        rec.record_reenrolment("legit-new-key"),
        Err(ReenrolmentError::AlreadyRecovered)
    );

    // Recording removal transitions directly to Recovered under the orphan key.
    rec.record_removal(removal("mgr-1", "delayed removal"));
    assert_eq!(rec.step(), RecoveryStep::Recovered);
    assert_eq!(
        rec.reenrolment
            .as_ref()
            .map(|r| r.new_device_key_id.as_str()),
        Some("orphan-key")
    );
}

/// Pins the current serde deserialization gap: a record whose
/// `reenrolment.new_device_key_id` equals `proof.device_key_id` bypasses the
/// `ForkedKey` check on load and reports `RecoveryStep::Recovered`.
#[test]
fn deserializing_forked_key_reenrolment_bypasses_guard_pinning_gap() {
    let bypassed = serde_json::json!({
        "author": "alice",
        "proof": proof_at(9),
        "removal": removal("mgr-1", "fork"),
        "reenrolment": Reenrolment {
            new_device_key_id: String::from("device-key-old"),
        },
    });
    let rec: ForkRecovery = serde_json::from_value(bypassed).unwrap();
    assert_eq!(rec.step(), RecoveryStep::Recovered);
    assert_eq!(
        rec.reenrolment
            .as_ref()
            .map(|r| r.new_device_key_id.as_str()),
        Some(rec.proof.device_key_id.as_str())
    );
}

/// Pins the current `record_removal` overwrite behavior: replaying a second
/// `ManagerRemoval` silently replaces `issued_by` and `reason` even after
/// recovery has already reached `RecoveryStep::Recovered`.
#[test]
fn record_removal_overwrites_prior_removal_even_after_recovered_pinning_gap() {
    let mut rec = ForkRecovery::new("alice", proof_at(14));
    rec.record_removal(removal("mgr-first", "initial audit reason"));
    rec.record_reenrolment("device-key-new").unwrap();
    assert_eq!(rec.step(), RecoveryStep::Recovered);

    rec.record_removal(removal("mgr-second", "overwritten during replay"));
    assert_eq!(rec.step(), RecoveryStep::Recovered);
    assert_eq!(
        rec.removal.as_ref().map(|r| r.issued_by.as_str()),
        Some("mgr-second")
    );
}

/// Verifies exact `ReenrolmentError` precedence in `record_reenrolment`:
/// `NotRemoved` takes precedence over `ForkedKey` before removal, and
/// `AlreadyRecovered` takes precedence over `ForkedKey` after recovery.
#[test]
fn reenrolment_error_precedence_checks_already_recovered_before_not_removed_and_forked_key() {
    let mut rec = ForkRecovery::new("alice", proof_at(20));
    // Offering the forked key before removal returns NotRemoved first.
    assert_eq!(
        rec.record_reenrolment("device-key-old"),
        Err(ReenrolmentError::NotRemoved)
    );

    rec.record_removal(removal("mgr-1", "fork at 20"));
    assert_eq!(
        rec.record_reenrolment("device-key-old"),
        Err(ReenrolmentError::ForkedKey)
    );
    assert_eq!(rec.record_reenrolment("device-key-new"), Ok(()));

    // Offering the forked key after recovery returns AlreadyRecovered first.
    assert_eq!(
        rec.record_reenrolment("device-key-old"),
        Err(ReenrolmentError::AlreadyRecovered)
    );
}

/// Pins the current exact-string key comparison in `record_reenrolment`:
/// empty strings, leading/trailing whitespace, and uppercase variants of the
/// forked key ID are currently accepted as distinct keys.
#[test]
fn key_comparison_is_exact_case_and_whitespace_sensitive_pinning_aliasing_gap() {
    for candidate in ["", " device-key-old ", "DEVICE-KEY-OLD"] {
        let mut rec = ForkRecovery::new("alice", proof_at(3));
        rec.record_removal(removal("mgr-1", "fork"));
        assert_eq!(
            rec.record_reenrolment(candidate),
            Ok(()),
            "expected current exact-string comparison to accept {candidate:?}"
        );
        assert_eq!(rec.step(), RecoveryStep::Recovered);
    }
}

/// The frozen `ChainState` implied by a `ForkRecovery` record stays identical
/// across removal, re-enrolment, and serde round-trips.
#[test]
fn chain_state_remains_frozen_across_serde_round_trip_and_repeated_recovery_queries() {
    let proof = proof_at(42);
    let mut rec = ForkRecovery::new("bob", proof.clone());
    let expected = ChainState::FrozenAtFork { proof };

    assert_eq!(rec.chain_state(), expected);
    rec.record_removal(removal("mgr-2", "backup restore fork"));
    assert_eq!(rec.chain_state(), expected);
    rec.record_reenrolment("device-key-fresh").unwrap();
    assert_eq!(rec.chain_state(), expected);

    let wire = serde_json::to_vec(&rec).unwrap();
    let restored: ForkRecovery = serde_json::from_slice(&wire).unwrap();
    assert_eq!(restored.chain_state(), expected);
    assert_eq!(
        restored.chain_state().event_decision(43),
        ApplyDecision::NotAppliedFrozen { fork_seq: 42 }
    );
}
