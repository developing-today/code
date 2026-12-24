//! Property-based tests for `id_store::fork_recovery` (Refs #22190, Refs #4405, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep,
    ReenrolmentError,
};
use proptest::prelude::*;

fn non_empty_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:-]{1,40}".prop_map(String::from)
}

fn fork_proof_strategy() -> impl Strategy<Value = ForkProof> {
    (
        non_empty_id(),
        non_empty_id(),
        any::<u64>(),
        non_empty_id(),
        non_empty_id(),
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn active_chain_always_applies_and_never_reports_frozen(seq in any::<u64>()) {
        let state = ChainState::Active;
        prop_assert!(!state.is_frozen());
        prop_assert_eq!(state.event_decision(seq), ApplyDecision::Applied);
    }

    #[test]
    fn frozen_chain_event_decision_matches_fork_seq_boundary(
        proof in fork_proof_strategy(),
        seq in any::<u64>(),
    ) {
        let fork_seq = proof.fork_seq;
        let state = ChainState::FrozenAtFork { proof };
        prop_assert!(state.is_frozen());
        prop_assert_eq!(state.event_decision(fork_seq), ApplyDecision::Applied);
        prop_assert_eq!(state.event_decision(0), ApplyDecision::Applied);

        if let Some(after) = fork_seq.checked_add(1) {
            prop_assert_eq!(
                state.event_decision(after),
                ApplyDecision::NotAppliedFrozen { fork_seq }
            );
        }

        let expected = if seq <= fork_seq {
            ApplyDecision::Applied
        } else {
            ApplyDecision::NotAppliedFrozen { fork_seq }
        };
        prop_assert_eq!(state.event_decision(seq), expected);
    }

    #[test]
    fn recovery_state_machine_enforces_ordering_and_rejects_forked_key(
        author in non_empty_id(),
        proof in fork_proof_strategy(),
        manager in non_empty_id(),
        reason in ".{0,80}",
        new_key in non_empty_id(),
        extra_key in non_empty_id(),
    ) {
        prop_assume!(new_key != proof.device_key_id);

        let mut recovery = ForkRecovery::new(author.clone(), proof.clone());
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingRemoval);
        prop_assert_eq!(
            recovery.chain_state(),
            ChainState::FrozenAtFork { proof: proof.clone() }
        );

        // Re-enrolment before removal is always refused, regardless of key.
        prop_assert_eq!(
            recovery.record_reenrolment(new_key.clone()),
            Err(ReenrolmentError::NotRemoved)
        );
        prop_assert_eq!(
            recovery.record_reenrolment(proof.device_key_id.clone()),
            Err(ReenrolmentError::NotRemoved)
        );
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingRemoval);

        // Manager removal advances to AwaitingReenrolment.
        recovery.record_removal(ManagerRemoval {
            issued_by: manager,
            reason,
        });
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingReenrolment);

        // Re-enrolling under the forked key is refused.
        prop_assert_eq!(
            recovery.record_reenrolment(proof.device_key_id.clone()),
            Err(ReenrolmentError::ForkedKey)
        );
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingReenrolment);

        // Re-enrolling under a distinct key completes recovery.
        prop_assert_eq!(recovery.record_reenrolment(new_key.clone()), Ok(()));
        prop_assert_eq!(recovery.step(), RecoveryStep::Recovered);
        prop_assert_eq!(
            recovery.reenrolment.as_ref().map(|r| r.new_device_key_id.as_str()),
            Some(new_key.as_str())
        );

        // Any subsequent re-enrolment attempt is refused with AlreadyRecovered.
        prop_assert_eq!(
            recovery.record_reenrolment(extra_key),
            Err(ReenrolmentError::AlreadyRecovered)
        );
        prop_assert_eq!(
            recovery.reenrolment.as_ref().map(|r| r.new_device_key_id.as_str()),
            Some(new_key.as_str())
        );
    }

    #[test]
    fn json_roundtrip_preserves_fork_recovery_across_all_steps(
        author in non_empty_id(),
        proof in fork_proof_strategy(),
        manager in non_empty_id(),
        reason in ".{0,64}",
        new_key in non_empty_id(),
    ) {
        prop_assume!(new_key != proof.device_key_id);

        let mut rec = ForkRecovery::new(author, proof);
        let json0 = serde_json::to_string(&rec).unwrap();
        prop_assert!(!json0.contains("\"removal\""));
        prop_assert!(!json0.contains("\"reenrolment\""));
        let decoded0: ForkRecovery = serde_json::from_str(&json0).unwrap();
        prop_assert_eq!(&decoded0, &rec);

        rec.record_removal(ManagerRemoval {
            issued_by: manager,
            reason,
        });
        let json1 = serde_json::to_string(&rec).unwrap();
        prop_assert!(json1.contains("\"removal\""));
        prop_assert!(!json1.contains("\"reenrolment\""));
        let decoded1: ForkRecovery = serde_json::from_str(&json1).unwrap();
        prop_assert_eq!(&decoded1, &rec);

        rec.record_reenrolment(new_key).unwrap();
        let json2 = serde_json::to_string(&rec).unwrap();
        let decoded2: ForkRecovery = serde_json::from_str(&json2).unwrap();
        prop_assert_eq!(&decoded2, &rec);
        prop_assert_eq!(decoded2.step(), RecoveryStep::Recovered);
    }
}
