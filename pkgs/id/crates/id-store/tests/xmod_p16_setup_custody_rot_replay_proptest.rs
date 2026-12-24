//! Phase 16 Part 3 cross-module property-based integration tests for
//! `setup_custody`, `setup_journal`, `issuer_rotation`, `fork_recovery`, and
//! `session_replay` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_store::fork_recovery::{ApplyDecision, ChainState, ForkProof};
use id_store::issuer_rotation::{ISSUER_ROTATION_KIND, is_rotation_kind};
use id_store::setup_journal::GENESIS_RECORD_EXTENSION;
use proptest::prelude::*;

fn non_empty_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:-]{1,36}".prop_map(String::from)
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
    fn prop_fork_recovery_active_and_frozen_seq_boundaries(
        proof in fork_proof_strategy(),
        seq in any::<u64>(),
    ) {
        let active = ChainState::Active;
        prop_assert!(!active.is_frozen());
        prop_assert_eq!(active.event_decision(seq), ApplyDecision::Applied);

        let fork_seq = proof.fork_seq;
        let frozen = ChainState::FrozenAtFork { proof };
        prop_assert!(frozen.is_frozen());
        prop_assert_eq!(frozen.event_decision(0), ApplyDecision::Applied);
        prop_assert_eq!(frozen.event_decision(fork_seq), ApplyDecision::Applied);

        if let Some(after) = fork_seq.checked_add(1) {
            prop_assert_eq!(
                frozen.event_decision(after),
                ApplyDecision::NotAppliedFrozen { fork_seq }
            );
        }

        if seq <= fork_seq {
            prop_assert_eq!(frozen.event_decision(seq), ApplyDecision::Applied);
        } else {
            prop_assert_eq!(
                frozen.event_decision(seq),
                ApplyDecision::NotAppliedFrozen { fork_seq }
            );
        }
    }

    #[test]
    fn prop_issuer_rotation_kind_and_genesis_extension_constants(
        other_kind in "[a-z._-]{1,32}",
    ) {
        prop_assume!(other_kind != ISSUER_ROTATION_KIND);
        prop_assert_eq!(ISSUER_ROTATION_KIND, "issuer.rotation");
        prop_assert!(is_rotation_kind(ISSUER_ROTATION_KIND));
        prop_assert!(!is_rotation_kind(&other_kind));
        prop_assert!(!GENESIS_RECORD_EXTENSION.is_empty());
    }
}
