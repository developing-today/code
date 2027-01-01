//! Pass-5 property-based audit tests for `id_store::fork_recovery` (Refs #22190).
//!
//! Validates:
//! - `ChainState::event_decision` oracle across `Active` and `FrozenAtFork` at arbitrary
//!   sequence boundaries (`0`, `fork_seq`, `fork_seq + 1`, `u64::MAX`).
//! - `ForkRecovery` state machine ordering: `AwaitingRemoval` -> `AwaitingReenrolment` ->
//!   `Recovered`, plus fail-closed `NotRemoved`, `ForkedKey`, and `AlreadyRecovered` errors.
//! - `serde_json` round-trips across all lifecycle stages and `#[serde(deny_unknown_fields)]`
//!   rejection of injected extra keys.

use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep,
    Reenrolment, ReenrolmentError,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z0-9._:-]{1,24}"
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
    #[test]
    fn chain_state_event_decision_matches_freeze_oracle(
        proof in arb_proof(),
        seq in any::<u64>(),
    ) {
        let active = ChainState::Active;
        prop_assert!(!active.is_frozen());
        prop_assert_eq!(active.event_decision(seq), ApplyDecision::Applied);
        prop_assert_eq!(active.event_decision(0), ApplyDecision::Applied);
        prop_assert_eq!(active.event_decision(u64::MAX), ApplyDecision::Applied);

        let frozen = ChainState::FrozenAtFork { proof: proof.clone() };
        prop_assert!(frozen.is_frozen());

        let expected = if seq <= proof.fork_seq {
            ApplyDecision::Applied
        } else {
            ApplyDecision::NotAppliedFrozen {
                fork_seq: proof.fork_seq,
            }
        };
        prop_assert_eq!(frozen.event_decision(seq), expected);
        prop_assert_eq!(frozen.event_decision(0), ApplyDecision::Applied);
        prop_assert_eq!(frozen.event_decision(proof.fork_seq), ApplyDecision::Applied);
        if proof.fork_seq < u64::MAX {
            prop_assert_eq!(
                frozen.event_decision(proof.fork_seq + 1),
                ApplyDecision::NotAppliedFrozen {
                    fork_seq: proof.fork_seq,
                }
            );
        }
    }

    #[test]
    fn fork_recovery_lifecycle_enforces_removal_and_fresh_key(
        author in arb_id(),
        proof in arb_proof(),
        manager in arb_id(),
        reason in arb_id(),
        new_key in arb_id(),
        extra_key in arb_id(),
    ) {
        prop_assume!(new_key != proof.device_key_id);

        let mut rec = ForkRecovery::new(author, proof.clone());
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);
        prop_assert_eq!(
            rec.chain_state(),
            ChainState::FrozenAtFork { proof: proof.clone() }
        );

        // Re-enrolment before removal is refused with NotRemoved (even with a fresh key).
        prop_assert_eq!(
            rec.record_reenrolment(new_key.clone()),
            Err(ReenrolmentError::NotRemoved)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);

        // Manager removal moves to AwaitingReenrolment.
        rec.record_removal(ManagerRemoval {
            issued_by: manager,
            reason,
        });
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);

        // Offering the forked key itself is refused with ForkedKey.
        prop_assert_eq!(
            rec.record_reenrolment(proof.device_key_id.clone()),
            Err(ReenrolmentError::ForkedKey)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);

        // Offering a distinct device key completes recovery.
        prop_assert_eq!(rec.record_reenrolment(new_key.clone()), Ok(()));
        prop_assert_eq!(rec.step(), RecoveryStep::Recovered);
        prop_assert_eq!(
            &rec.reenrolment,
            &Some(Reenrolment {
                new_device_key_id: new_key,
            })
        );

        // Any further re-enrolment attempt fails with AlreadyRecovered.
        prop_assert_eq!(
            rec.record_reenrolment(extra_key),
            Err(ReenrolmentError::AlreadyRecovered)
        );
        // The old chain remains frozen at its fork proof.
        prop_assert_eq!(rec.chain_state(), ChainState::FrozenAtFork { proof });
    }

    #[test]
    fn json_roundtrip_and_deny_unknown_fields(
        author in arb_id(),
        proof in arb_proof(),
        manager in arb_id(),
        reason in arb_id(),
        new_key in arb_id(),
    ) {
        prop_assume!(new_key != proof.device_key_id);

        // Stage 1: AwaitingRemoval
        let mut rec = ForkRecovery::new(author, proof.clone());
        let json1 = serde_json::to_string(&rec)
            .map_err(|err| TestCaseError::fail(format!("serialize stage 1 failed: {err}")))?;
        let dec1: ForkRecovery = serde_json::from_str(&json1)
            .map_err(|err| TestCaseError::fail(format!("deserialize stage 1 failed: {err}")))?;
        prop_assert_eq!(&dec1, &rec);

        // Stage 2: AwaitingReenrolment
        rec.record_removal(ManagerRemoval {
            issued_by: manager,
            reason,
        });
        let json2 = serde_json::to_string(&rec)
            .map_err(|err| TestCaseError::fail(format!("serialize stage 2 failed: {err}")))?;
        let dec2: ForkRecovery = serde_json::from_str(&json2)
            .map_err(|err| TestCaseError::fail(format!("deserialize stage 2 failed: {err}")))?;
        prop_assert_eq!(&dec2, &rec);

        // Stage 3: Recovered
        rec.record_reenrolment(new_key)
            .map_err(|err| TestCaseError::fail(format!("reenrolment failed: {err:?}")))?;
        let json3 = serde_json::to_string(&rec)
            .map_err(|err| TestCaseError::fail(format!("serialize stage 3 failed: {err}")))?;
        let dec3: ForkRecovery = serde_json::from_str(&json3)
            .map_err(|err| TestCaseError::fail(format!("deserialize stage 3 failed: {err}")))?;
        prop_assert_eq!(&dec3, &rec);

        // Injecting an unknown field fails closed on ForkRecovery and ForkProof.
        let mut rec_obj: serde_json::Value = serde_json::from_str(&json3)
            .map_err(|err| TestCaseError::fail(format!("parse json3 value failed: {err}")))?;
        if let Some(map) = rec_obj.as_object_mut() {
            map.insert("unexpected_audit_field".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<ForkRecovery>(rec_obj).is_err());

        let mut proof_obj: serde_json::Value = serde_json::to_value(&proof)
            .map_err(|err| TestCaseError::fail(format!("proof to_value failed: {err}")))?;
        if let Some(map) = proof_obj.as_object_mut() {
            map.insert("extra_key".to_owned(), serde_json::Value::Null);
        }
        prop_assert!(serde_json::from_value::<ForkProof>(proof_obj).is_err());
    }
}
