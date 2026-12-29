//! Property-based audit tests for `id_store::fork_recovery`.
//!
//! Run tag: `023236` (model: `Gemini`, generic runtime name).
//! Validates `ChainState::event_decision` freeze boundary monotonicity,
//! `ForkRecovery` state-machine transitions (`AwaitingRemoval` ->
//! `AwaitingReenrolment` -> `Recovered`), forked-key refusal, strict
//! `#[serde(deny_unknown_fields)]` JSON round-trips, and characterization of
//! inconsistent `(removal: None, reenrolment: Some(_))` deserialization.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep, Reenrolment,
    ReenrolmentError,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,32}"
}

fn arb_proof() -> impl Strategy<Value = ForkProof> {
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
    (arb_id(), "[a-zA-Z0-9 .,:;_-]{0,64}")
        .prop_map(|(issued_by, reason)| ManagerRemoval { issued_by, reason })
}

proptest! {
    #[test]
    fn prop_active_chain_applies_every_seq(seq in any::<u64>()) {
        let state = ChainState::Active;
        prop_assert!(!state.is_frozen());
        prop_assert_eq!(state.event_decision(seq), ApplyDecision::Applied);
    }

    #[test]
    fn prop_frozen_chain_boundary_is_exact(
        proof in arb_proof(),
        seq in prop_oneof![Just(0u64), Just(u64::MAX), any::<u64>()],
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
    }

    #[test]
    fn prop_recovery_lifecycle_enforces_order_and_refuses_forked_key(
        author in arb_id(),
        proof in arb_proof(),
        removal in arb_removal(),
        new_key in arb_id(),
        extra_key in arb_id(),
    ) {
        prop_assume!(new_key != proof.device_key_id);
        let old_key = proof.device_key_id.clone();

        let mut rec = ForkRecovery::new(author.clone(), proof.clone());
        prop_assert_eq!(rec.author.as_str(), author.as_str());
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);
        prop_assert!(rec.chain_state().is_frozen());
        prop_assert_eq!(
            rec.record_reenrolment(new_key.clone()),
            Err(ReenrolmentError::NotRemoved)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);

        rec.record_removal(removal);
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);
        prop_assert_eq!(
            rec.record_reenrolment(old_key),
            Err(ReenrolmentError::ForkedKey)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);

        prop_assert_eq!(rec.record_reenrolment(new_key), Ok(()));
        prop_assert_eq!(rec.step(), RecoveryStep::Recovered);
        prop_assert_eq!(
            rec.record_reenrolment(extra_key),
            Err(ReenrolmentError::AlreadyRecovered)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::Recovered);
    }

    #[test]
    fn prop_serde_roundtrip_and_deny_unknown_fields_across_stages(
        author in arb_id(),
        proof in arb_proof(),
        removal in arb_removal(),
        new_key in arb_id(),
        extra_field in "[a-z]{3,12}_extra",
    ) {
        prop_assume!(new_key != proof.device_key_id);

        // Stage 1: AwaitingRemoval (optional fields omitted in JSON)
        let mut rec = ForkRecovery::new(author, proof.clone());
        let j1 = serde_json::to_string(&rec).unwrap();
        prop_assert!(!j1.contains("\"removal\""));
        prop_assert!(!j1.contains("\"reenrolment\""));
        let back1: ForkRecovery = serde_json::from_str(&j1).unwrap();
        prop_assert_eq!(back1, rec.clone());

        // Stage 2: AwaitingReenrolment
        rec.record_removal(removal);
        let j2 = serde_json::to_string(&rec).unwrap();
        let back2: ForkRecovery = serde_json::from_str(&j2).unwrap();
        prop_assert_eq!(back2, rec.clone());

        // Stage 3: Recovered
        rec.record_reenrolment(new_key).unwrap();
        let j3 = serde_json::to_string(&rec).unwrap();
        let back3: ForkRecovery = serde_json::from_str(&j3).unwrap();
        prop_assert_eq!(back3, rec.clone());

        // Unknown field injection must fail deserialization
        let mut val = serde_json::to_value(&rec).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert(extra_field, serde_json::json!(42));
        prop_assert!(serde_json::from_value::<ForkRecovery>(val).is_err());

        // ChainState round-trip
        let frozen = ChainState::FrozenAtFork { proof };
        let sj = serde_json::to_string(&frozen).unwrap();
        let sback: ChainState = serde_json::from_str(&sj).unwrap();
        prop_assert_eq!(sback, frozen);
    }

    #[test]
    fn prop_deserialized_none_removal_with_some_reenrolment_characterization(
        author in arb_id(),
        proof in arb_proof(),
        new_key in arb_id(),
    ) {
        prop_assume!(new_key != proof.device_key_id);
        let raw = serde_json::json!({
            "author": author,
            "proof": proof,
            "reenrolment": Reenrolment { new_device_key_id: new_key.clone() },
        });
        let mut rec: ForkRecovery = serde_json::from_value(raw).unwrap();
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);
        prop_assert_eq!(
            rec.record_reenrolment(new_key),
            Err(ReenrolmentError::AlreadyRecovered)
        );
    }
}
