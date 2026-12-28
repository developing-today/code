#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::fork_recovery` (run 024649).
//!
//! Covers `ChainState::event_decision` freeze boundary semantics, recovery
//! state-machine ordering and error precedence (`NotRemoved`, `ForkedKey`,
//! `AlreadyRecovered`), freeze persistence across recovery steps, and strict
//! `serde(deny_unknown_fields)` JSON roundtrips.

use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep, Reenrolment,
    ReenrolmentError,
};
use proptest::prelude::*;

fn ident_str() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-z0-9_-]{1,24}").unwrap()
}

fn arb_fork_proof() -> impl Strategy<Value = ForkProof> {
    (
        ident_str(),
        ident_str(),
        any::<u64>(),
        ident_str(),
        ident_str(),
    )
        .prop_map(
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
    (ident_str(), ident_str()).prop_map(|(issued_by, reason)| ManagerRemoval { issued_by, reason })
}

proptest! {
    #[test]
    fn active_chain_is_unfrozen_and_applies_every_sequence(seq in any::<u64>()) {
        let state = ChainState::Active;
        prop_assert!(!state.is_frozen());
        prop_assert_eq!(state.event_decision(seq), ApplyDecision::Applied);
    }

    #[test]
    fn frozen_chain_event_decision_matches_exact_fork_seq_boundary(
        proof in arb_fork_proof(),
        seq in any::<u64>(),
    ) {
        let fork_seq = proof.fork_seq;
        let state = ChainState::FrozenAtFork { proof };
        prop_assert!(state.is_frozen());

        if seq <= fork_seq {
            prop_assert_eq!(state.event_decision(seq), ApplyDecision::Applied);
        } else {
            prop_assert_eq!(
                state.event_decision(seq),
                ApplyDecision::NotAppliedFrozen { fork_seq }
            );
        }

        // Explicitly check boundary neighbors.
        prop_assert_eq!(state.event_decision(fork_seq), ApplyDecision::Applied);
        if let Some(after) = fork_seq.checked_add(1) {
            prop_assert_eq!(
                state.event_decision(after),
                ApplyDecision::NotAppliedFrozen { fork_seq }
            );
        }
    }

    #[test]
    fn reenrolment_before_removal_always_fails_with_not_removed(
        author in ident_str(),
        proof in arb_fork_proof(),
        offered_key in ident_str(),
        try_forked_key in any::<bool>(),
    ) {
        let key_to_try = if try_forked_key {
            proof.device_key_id.clone()
        } else {
            offered_key
        };
        let mut recovery = ForkRecovery::new(author, proof.clone());
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingRemoval);
        prop_assert_eq!(
            recovery.record_reenrolment(key_to_try),
            Err(ReenrolmentError::NotRemoved)
        );
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingRemoval);
        prop_assert_eq!(recovery.reenrolment.as_ref(), None);
        prop_assert_eq!(recovery.chain_state(), ChainState::FrozenAtFork { proof });
    }

    #[test]
    fn full_recovery_enforces_forked_key_ban_and_already_recovered_precedence(
        author in ident_str(),
        proof in arb_fork_proof(),
        removal in arb_removal(),
        new_key in ident_str(),
        later_key in ident_str(),
    ) {
        prop_assume!(new_key != proof.device_key_id);
        let mut recovery = ForkRecovery::new(author, proof.clone());

        recovery.record_removal(removal.clone());
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingReenrolment);

        // Re-enrolling under the forked key is always refused.
        prop_assert_eq!(
            recovery.record_reenrolment(proof.device_key_id.clone()),
            Err(ReenrolmentError::ForkedKey)
        );
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingReenrolment);
        prop_assert_eq!(recovery.reenrolment.as_ref(), None);

        // Re-enrolling under a distinct key completes recovery.
        prop_assert_eq!(recovery.record_reenrolment(new_key.clone()), Ok(()));
        prop_assert_eq!(recovery.step(), RecoveryStep::Recovered);
        prop_assert_eq!(
            recovery.reenrolment.as_ref(),
            Some(&Reenrolment {
                new_device_key_id: new_key.clone(),
            })
        );

        // Once recovered, any further attempt returns AlreadyRecovered (even with forked key).
        prop_assert_eq!(
            recovery.record_reenrolment(proof.device_key_id.clone()),
            Err(ReenrolmentError::AlreadyRecovered)
        );
        prop_assert_eq!(
            recovery.record_reenrolment(later_key),
            Err(ReenrolmentError::AlreadyRecovered)
        );
        prop_assert_eq!(
            recovery.reenrolment.as_ref(),
            Some(&Reenrolment {
                new_device_key_id: new_key,
            })
        );
        // The forked chain stays frozen throughout recovery.
        prop_assert_eq!(recovery.chain_state(), ChainState::FrozenAtFork { proof });
    }

    #[test]
    fn fork_recovery_json_roundtrip_omits_none_fields_and_denies_unknown_fields(
        author in ident_str(),
        proof in arb_fork_proof(),
        removal in proptest::option::of(arb_removal()),
        new_key in ident_str(),
    ) {
        let mut recovery = ForkRecovery::new(author, proof.clone());
        if let Some(rem) = removal {
            recovery.record_removal(rem);
            if new_key != proof.device_key_id {
                recovery.record_reenrolment(new_key).unwrap();
            }
        }

        let json = serde_json::to_string(&recovery).unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let obj = value.as_object().unwrap();
        prop_assert_eq!(obj.contains_key("removal"), recovery.removal.is_some());
        prop_assert_eq!(obj.contains_key("reenrolment"), recovery.reenrolment.is_some());

        let decoded: ForkRecovery = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, recovery);

        value
            .as_object_mut()
            .unwrap()
            .insert("unknown_extra".to_owned(), serde_json::json!(123));
        let mutated = serde_json::to_string(&value).unwrap();
        prop_assert!(serde_json::from_str::<ForkRecovery>(&mutated).is_err());
    }
}
