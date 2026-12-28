//! Property-based audit tests for `id_store::fork_recovery` (run 173116).
//!
//! Refs #22190.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep,
    ReenrolmentError,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,24}"
}

fn arb_fork_proof() -> impl Strategy<Value = ForkProof> {
    (arb_id(), arb_id(), any::<u64>(), arb_id(), arb_id()).prop_map(
        |(chain_id, device_key_id, fork_seq, first_head, second_head)| ForkProof {
            chain_id,
            device_key_id,
            fork_seq,
            first_head,
            second_head,
        },
    )
}

fn arb_removal() -> impl Strategy<Value = ManagerRemoval> {
    (arb_id(), "[a-zA-Z0-9 _.-]{1,40}").prop_map(|(issued_by, reason)| ManagerRemoval {
        issued_by,
        reason,
    })
}

proptest! {
    /// `ChainState::Active` applies every `u64` sequence, while `FrozenAtFork`
    /// applies iff `seq <= fork_seq` and refuses every `seq > fork_seq`.
    #[test]
    fn chain_state_event_decision_respects_fork_seq_boundary(
        proof in arb_fork_proof(),
        seq in any::<u64>(),
    ) {
        let active = ChainState::Active;
        prop_assert!(!active.is_frozen());
        prop_assert_eq!(active.event_decision(seq), ApplyDecision::Applied);

        let fork_seq = proof.fork_seq;
        let frozen = ChainState::FrozenAtFork { proof };
        prop_assert!(frozen.is_frozen());
        if seq <= fork_seq {
            prop_assert_eq!(frozen.event_decision(seq), ApplyDecision::Applied);
        } else {
            prop_assert_eq!(
                frozen.event_decision(seq),
                ApplyDecision::NotAppliedFrozen { fork_seq }
            );
        }
    }

    /// `ForkRecovery` enforces the exact recovery state machine:
    /// `AwaitingRemoval` -> (removal) -> `AwaitingReenrolment` -> (distinct key) -> `Recovered`.
    /// Re-enrolment before removal returns `NotRemoved`, reusing the forked key
    /// returns `ForkedKey`, and any second re-enrolment returns `AlreadyRecovered`.
    #[test]
    fn fork_recovery_state_machine_and_key_guards(
        author in arb_id(),
        proof in arb_fork_proof(),
        removal in arb_removal(),
        candidate_key in arb_id(),
        second_key in arb_id(),
    ) {
        let forked_key = proof.device_key_id.clone();
        let mut rec = ForkRecovery::new(author, proof.clone());
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);
        prop_assert_eq!(rec.chain_state(), ChainState::FrozenAtFork { proof: proof.clone() });

        // Re-enrolment prior to removal is always refused with NotRemoved.
        prop_assert_eq!(
            rec.record_reenrolment(candidate_key.clone()),
            Err(ReenrolmentError::NotRemoved)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);

        // Manager removal transitions to AwaitingReenrolment.
        rec.record_removal(removal);
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);

        // Re-enrolment with the forked key is always refused.
        prop_assert_eq!(
            rec.record_reenrolment(forked_key.clone()),
            Err(ReenrolmentError::ForkedKey)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);

        // Re-enrolment with a distinct key succeeds and transitions to Recovered.
        if candidate_key != forked_key {
            prop_assert_eq!(rec.record_reenrolment(candidate_key.clone()), Ok(()));
            prop_assert_eq!(rec.step(), RecoveryStep::Recovered);
            prop_assert_eq!(
                rec.reenrolment.as_ref().map(|r| r.new_device_key_id.as_str()),
                Some(candidate_key.as_str())
            );
            // Any further re-enrolment attempt returns AlreadyRecovered.
            prop_assert_eq!(
                rec.record_reenrolment(second_key),
                Err(ReenrolmentError::AlreadyRecovered)
            );
            // Chain state remains frozen at the original proof.
            prop_assert_eq!(rec.chain_state(), ChainState::FrozenAtFork { proof });
        }
    }

    /// JSON serialization round-trips `ForkRecovery` identically across all three
    /// recovery stages and rejects unknown fields (`deny_unknown_fields`).
    #[test]
    fn fork_recovery_serde_roundtrip_and_deny_unknown_fields(
        author in arb_id(),
        proof in arb_fork_proof(),
        removal in prop::option::of(arb_removal()),
        new_key in arb_id(),
    ) {
        let mut rec = ForkRecovery::new(author, proof.clone());
        if let Some(rem) = removal {
            rec.record_removal(rem);
            if new_key != proof.device_key_id {
                rec.record_reenrolment(new_key).unwrap();
            }
        }
        let json = serde_json::to_string(&rec).unwrap();
        let decoded: ForkRecovery = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &rec);

        // Injecting an unknown field must be rejected by deny_unknown_fields.
        let mut obj: serde_json::Value = serde_json::from_str(&json).unwrap();
        obj.as_object_mut()
            .unwrap()
            .insert("unexpected_extra_field".to_owned(), serde_json::Value::Bool(true));
        let rejected: Result<ForkRecovery, _> = serde_json::from_value(obj);
        prop_assert!(rejected.is_err());
    }
}
