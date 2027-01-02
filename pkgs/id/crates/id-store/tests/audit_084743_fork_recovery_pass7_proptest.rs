//! Pass 7 property-based integration tests for `id_store::fork_recovery`
//! (`ChainState::event_decision`, `ForkRecovery` state machine ordering,
//! forked-key re-enrolment refusal, and strict `serde_json` round-trips).

use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep,
    ReenrolmentError,
};
use proptest::prelude::*;

fn arb_fork_proof() -> impl Strategy<Value = ForkProof> {
    (
        "[a-z0-9_-]{1,16}",
        "[a-z0-9_-]{1,16}",
        any::<u64>(),
        "[a-f0-9]{8,16}",
        "[a-f0-9]{8,16}",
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

    /// `ChainState::Active` always applies any sequence number, while
    /// `ChainState::FrozenAtFork` applies `seq <= proof.fork_seq` and refuses
    /// `seq > proof.fork_seq` with `NotAppliedFrozen { fork_seq }`.
    #[test]
    fn prop_chain_state_freeze_boundary_oracle(
        proof in arb_fork_proof(),
        seq in any::<u64>(),
    ) {
        prop_assert!(!ChainState::Active.is_frozen());
        prop_assert_eq!(ChainState::Active.event_decision(seq), ApplyDecision::Applied);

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
    }

    /// `ForkRecovery` enforces `AwaitingRemoval -> AwaitingReenrolment -> Recovered`,
    /// rejects re-enrolment before removal, rejects the forked device key, and
    /// rejects duplicate re-enrolment after recovery while keeping `chain_state` frozen.
    #[test]
    fn prop_recovery_state_machine_order_and_forked_key_refusal(
        author in "[a-z0-9_-]{1,16}",
        proof in arb_fork_proof(),
        issuer in "[a-z0-9_-]{1,16}",
        reason in "[a-z0-9 _-]{1,24}",
        new_key in "[a-z0-9_-]{1,16}",
        second_key in "[a-z0-9_-]{1,16}",
    ) {
        prop_assume!(new_key != proof.device_key_id);

        let mut rec = ForkRecovery::new(author, proof.clone());
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);
        prop_assert!(rec.chain_state().is_frozen());
        prop_assert_eq!(
            rec.record_reenrolment(new_key.clone()),
            Err(ReenrolmentError::NotRemoved)
        );

        rec.record_removal(ManagerRemoval {
            issued_by: issuer,
            reason,
        });
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);

        prop_assert_eq!(
            rec.record_reenrolment(proof.device_key_id.clone()),
            Err(ReenrolmentError::ForkedKey)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);

        prop_assert_eq!(rec.record_reenrolment(new_key), Ok(()));
        prop_assert_eq!(rec.step(), RecoveryStep::Recovered);
        prop_assert!(rec.chain_state().is_frozen());

        prop_assert_eq!(
            rec.record_reenrolment(second_key),
            Err(ReenrolmentError::AlreadyRecovered)
        );
    }

    /// `ForkRecovery` and `ChainState` round-trip losslessly through JSON and
    /// reject unknown fields per `#[serde(deny_unknown_fields)]`.
    #[test]
    fn prop_fork_recovery_json_roundtrip_and_deny_unknown_fields(
        author in "[a-z0-9_-]{1,16}",
        proof in arb_fork_proof(),
        issuer in "[a-z0-9_-]{1,16}",
        reason in "[a-z0-9 _-]{1,24}",
        new_key in "[a-z0-9_-]{1,16}",
    ) {
        prop_assume!(new_key != proof.device_key_id);

        let mut rec = ForkRecovery::new(author, proof.clone());
        let json_initial = serde_json::to_string(&rec)
            .map_err(|e| TestCaseError::fail(format!("to_string initial: {e}")))?;
        let decoded_initial: ForkRecovery = serde_json::from_str(&json_initial)
            .map_err(|e| TestCaseError::fail(format!("from_str initial: {e}")))?;
        prop_assert_eq!(decoded_initial, rec.clone());

        rec.record_removal(ManagerRemoval {
            issued_by: issuer,
            reason,
        });
        rec.record_reenrolment(new_key)
            .map_err(|e| TestCaseError::fail(format!("record_reenrolment: {e:?}")))?;

        let json_recovered = serde_json::to_string(&rec)
            .map_err(|e| TestCaseError::fail(format!("to_string recovered: {e}")))?;
        let decoded_recovered: ForkRecovery = serde_json::from_str(&json_recovered)
            .map_err(|e| TestCaseError::fail(format!("from_str recovered: {e}")))?;
        prop_assert_eq!(decoded_recovered, rec);

        let mut val: serde_json::Value = serde_json::from_str(&json_recovered)
            .map_err(|e| TestCaseError::fail(format!("parse value: {e}")))?;
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra_field".to_owned(), serde_json::json!(true));
        }
        let tampered = serde_json::to_string(&val)
            .map_err(|e| TestCaseError::fail(format!("serialize tampered: {e}")))?;
        prop_assert!(serde_json::from_str::<ForkRecovery>(&tampered).is_err());
    }
}
