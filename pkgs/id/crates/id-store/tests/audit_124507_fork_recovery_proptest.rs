#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::fork_recovery`
//! (`pkgs/id/crates/id-store/src/fork_recovery.rs`).
//!
//! Run telemetry: model=Gemini (generic runtime), UTC=2026-12-26T12:45:07Z,
//! local=2026-12-26T06:45:07-06:00.

use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep,
    ReenrolmentError,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,24}"
}

fn arb_proof() -> impl Strategy<Value = ForkProof> {
    (
        arb_ident(),
        arb_ident(),
        any::<u64>(),
        arb_ident(),
        arb_ident(),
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn prop_chain_state_event_decision_threshold_and_is_frozen(
        proof in arb_proof(),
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

        // Boundary checks around fork_seq
        prop_assert_eq!(frozen.event_decision(0), ApplyDecision::Applied);
        prop_assert_eq!(frozen.event_decision(fork_seq), ApplyDecision::Applied);
        if let Some(after) = fork_seq.checked_add(1) {
            prop_assert_eq!(
                frozen.event_decision(after),
                ApplyDecision::NotAppliedFrozen { fork_seq }
            );
        }
    }

    #[test]
    fn prop_recovery_lifecycle_enforces_removal_and_rejects_forked_key(
        author in arb_ident(),
        proof in arb_proof(),
        manager in arb_ident(),
        reason in arb_ident(),
        new_key in arb_ident(),
        later_key in arb_ident(),
    ) {
        let forked_key = proof.device_key_id.clone();
        let mut rec = ForkRecovery::new(author, proof.clone());

        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);
        prop_assert_eq!(rec.chain_state(), ChainState::FrozenAtFork { proof: proof.clone() });

        // Re-enrolment before removal is always refused.
        prop_assert_eq!(
            rec.record_reenrolment(new_key.clone()),
            Err(ReenrolmentError::NotRemoved)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);

        // Manager removal transitions to AwaitingReenrolment.
        rec.record_removal(ManagerRemoval {
            issued_by: manager,
            reason,
        });
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);

        // Re-enrolling under the forked key is always refused.
        prop_assert_eq!(
            rec.record_reenrolment(forked_key.clone()),
            Err(ReenrolmentError::ForkedKey)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);

        // Distinct key succeeds and locks recovery as Recovered.
        if new_key != forked_key {
            prop_assert_eq!(rec.record_reenrolment(new_key.clone()), Ok(()));
            prop_assert_eq!(rec.step(), RecoveryStep::Recovered);
            prop_assert_eq!(
                rec.reenrolment.as_ref().map(|r| r.new_device_key_id.as_str()),
                Some(new_key.as_str())
            );
            prop_assert_eq!(
                rec.record_reenrolment(later_key),
                Err(ReenrolmentError::AlreadyRecovered)
            );
            // Chain state remains frozen at the original proof even after recovery.
            prop_assert_eq!(rec.chain_state(), ChainState::FrozenAtFork { proof });
        }
    }

    #[test]
    fn prop_fork_recovery_json_roundtrip_and_deny_unknown_fields(
        author in arb_ident(),
        proof in arb_proof(),
        manager in arb_ident(),
        reason in arb_ident(),
        new_key in arb_ident(),
    ) {
        let mut rec = ForkRecovery::new(author, proof.clone());
        let json_fresh = serde_json::to_string(&rec).unwrap();
        prop_assert!(!json_fresh.contains("\"removal\""));
        prop_assert!(!json_fresh.contains("\"reenrolment\""));
        let decoded_fresh: ForkRecovery = serde_json::from_str(&json_fresh).unwrap();
        prop_assert_eq!(decoded_fresh, rec.clone());

        rec.record_removal(ManagerRemoval {
            issued_by: manager,
            reason,
        });
        if new_key != proof.device_key_id {
            rec.record_reenrolment(new_key).unwrap();
        }
        let json_full = serde_json::to_string(&rec).unwrap();
        let decoded_full: ForkRecovery = serde_json::from_str(&json_full).unwrap();
        prop_assert_eq!(decoded_full, rec);

        // Injecting an unknown field must fail closed (#[serde(deny_unknown_fields)]).
        let mut val: serde_json::Value = serde_json::from_str(&json_full).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        prop_assert!(serde_json::from_value::<ForkRecovery>(val).is_err());
    }
}
