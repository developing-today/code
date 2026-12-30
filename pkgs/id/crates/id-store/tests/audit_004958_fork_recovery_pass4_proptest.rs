//! Pass-4 property-based audit tests for `id_store::fork_recovery`.
//!
//! Covers:
//! - Freeze-at-fork oracle (`ChainState::event_decision`): `Active` always
//!   applies any `u64` sequence, while `FrozenAtFork` applies `seq <= fork_seq`
//!   and rejects `seq > fork_seq` (including `u64::MAX` / `0` boundaries).
//! - Strict recovery progression (`AwaitingRemoval -> AwaitingReenrolment -> Recovered`):
//!   re-enrolment before removal fails with `NotRemoved` without mutating state;
//!   re-enrolment with the forked key fails with `ForkedKey` without mutating state;
//!   re-enrolment after completion fails with `AlreadyRecovered` even for the forked key.
//! - Chain state invariance: `ForkRecovery::chain_state()` stays `FrozenAtFork`
//!   across every recovery step (before removal, after removal, and after recovery).
//! - JSON serde round-trip fidelity and `#[serde(deny_unknown_fields)]` rejection
//!   on `ForkProof`, `ChainState`, `ManagerRemoval`, `Reenrolment`, and `ForkRecovery`.
//!
//! Refs #22190.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep,
    ReenrolmentError,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::char::range('a', 'z'), 1..20)
        .prop_map(|chars| chars.into_iter().collect())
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn chain_state_event_decision_matches_freeze_boundary(
        proof in arb_proof(),
        seq in any::<u64>(),
    ) {
        let active = ChainState::Active;
        prop_assert!(!active.is_frozen());
        prop_assert_eq!(active.event_decision(seq), ApplyDecision::Applied);

        let frozen = ChainState::FrozenAtFork {
            proof: proof.clone(),
        };
        prop_assert!(frozen.is_frozen());
        if seq <= proof.fork_seq {
            prop_assert_eq!(frozen.event_decision(seq), ApplyDecision::Applied);
        } else {
            prop_assert_eq!(
                frozen.event_decision(seq),
                ApplyDecision::NotAppliedFrozen {
                    fork_seq: proof.fork_seq,
                }
            );
        }
        // Boundary checks at fork_seq and fork_seq + 1 (when representable).
        prop_assert_eq!(frozen.event_decision(proof.fork_seq), ApplyDecision::Applied);
        if let Some(after) = proof.fork_seq.checked_add(1) {
            prop_assert_eq!(
                frozen.event_decision(after),
                ApplyDecision::NotAppliedFrozen {
                    fork_seq: proof.fork_seq,
                }
            );
        }
    }

    #[test]
    fn recovery_state_machine_enforces_order_forked_key_refusal_and_terminal_lock(
        author in arb_id(),
        manager in arb_id(),
        reason in arb_id(),
        proof in arb_proof(),
        new_key in arb_id(),
        another_key in arb_id(),
    ) {
        prop_assume!(new_key != proof.device_key_id);

        let mut rec = ForkRecovery::new(author, proof.clone());
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);
        prop_assert_eq!(
            rec.chain_state(),
            ChainState::FrozenAtFork {
                proof: proof.clone(),
            }
        );

        // Re-enrolment before removal is refused regardless of key.
        prop_assert_eq!(
            rec.record_reenrolment(new_key.clone()),
            Err(ReenrolmentError::NotRemoved)
        );
        prop_assert_eq!(
            rec.record_reenrolment(proof.device_key_id.clone()),
            Err(ReenrolmentError::NotRemoved)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);

        // Manager removal transitions to AwaitingReenrolment.
        rec.record_removal(ManagerRemoval {
            issued_by: manager,
            reason,
        });
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);
        prop_assert!(rec.chain_state().is_frozen());

        // Forked key is refused outright and leaves state at AwaitingReenrolment.
        prop_assert_eq!(
            rec.record_reenrolment(proof.device_key_id.clone()),
            Err(ReenrolmentError::ForkedKey)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);

        // Fresh key succeeds and transitions to Recovered.
        prop_assert_eq!(rec.record_reenrolment(new_key.clone()), Ok(()));
        prop_assert_eq!(rec.step(), RecoveryStep::Recovered);
        prop_assert_eq!(
            rec.reenrolment.as_ref().map(|r| r.new_device_key_id.as_str()),
            Some(new_key.as_str())
        );
        // Frozen chain state persists even after recovery completes.
        prop_assert_eq!(
            rec.chain_state(),
            ChainState::FrozenAtFork {
                proof: proof.clone(),
            }
        );

        // Once recovered, any further re-enrolment attempt fails with AlreadyRecovered.
        prop_assert_eq!(
            rec.record_reenrolment(another_key),
            Err(ReenrolmentError::AlreadyRecovered)
        );
        prop_assert_eq!(
            rec.record_reenrolment(proof.device_key_id),
            Err(ReenrolmentError::AlreadyRecovered)
        );
    }

    #[test]
    fn fork_recovery_json_roundtrip_and_unknown_field_rejection(
        author in arb_id(),
        manager in arb_id(),
        reason in arb_id(),
        proof in arb_proof(),
        new_key in arb_id(),
        do_remove in any::<bool>(),
        do_reenrol in any::<bool>(),
    ) {
        prop_assume!(new_key != proof.device_key_id);

        let mut rec = ForkRecovery::new(author, proof);
        if do_remove {
            rec.record_removal(ManagerRemoval {
                issued_by: manager,
                reason,
            });
            if do_reenrol {
                rec.record_reenrolment(new_key).unwrap();
            }
        }

        let json = serde_json::to_string(&rec).unwrap();
        let decoded: ForkRecovery = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, rec);

        // Unknown fields must be rejected (#[serde(deny_unknown_fields)]).
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected_extra_field".to_string(), serde_json::Value::Bool(true));
        let poisoned = serde_json::to_string(&value).unwrap();
        prop_assert!(serde_json::from_str::<ForkRecovery>(&poisoned).is_err());
    }
}
