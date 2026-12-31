//! Property-based audit suite for [`id_store::fork_recovery`].
//!
//! Validates `ChainState::Active` vs `ChainState::FrozenAtFork` boundary
//! decisions across `0`, `fork_seq`, `fork_seq + 1`, and `u64::MAX`,
//! `ForkRecovery` state-machine progression (`AwaitingRemoval` ->
//! `AwaitingReenrolment` -> `Recovered`), `ReenrolmentError` refusal and
//! precedence (`NotRemoved`, `ForkedKey`, `AlreadyRecovered`), persistent
//! freeze semantics across recovery steps, and strict JSON serde round-trips
//! with `#[serde(deny_unknown_fields)]` enforcement.
//!
//! Refs #22190, Refs #4405 (`IDEA-0126`).

use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep, Reenrolment,
    ReenrolmentError,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:-]{1,48}"
}

fn arb_proof() -> impl Strategy<Value = ForkProof> {
    (
        arb_id(),
        arb_id(),
        prop_oneof![Just(0u64), any::<u64>(), Just(u64::MAX)],
        arb_id(),
        arb_id(),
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
    (arb_id(), "[a-zA-Z0-9 ,.;:_-]{1,64}")
        .prop_map(|(issued_by, reason)| ManagerRemoval { issued_by, reason })
}

proptest! {
    #[test]
    fn prop_chain_state_event_decision_boundary_contract(
        proof in arb_proof(),
        seq in prop_oneof![Just(0u64), any::<u64>(), Just(u64::MAX)],
    ) {
        let active = ChainState::Active;
        prop_assert!(!active.is_frozen());
        prop_assert_eq!(active.event_decision(seq), ApplyDecision::Applied);

        let fork_seq = proof.fork_seq;
        let frozen = ChainState::FrozenAtFork { proof };
        prop_assert!(frozen.is_frozen());

        // Exact boundary at fork_seq always applies.
        prop_assert_eq!(frozen.event_decision(fork_seq), ApplyDecision::Applied);
        prop_assert_eq!(frozen.event_decision(0), ApplyDecision::Applied);

        // Any seq strictly greater than fork_seq is NotAppliedFrozen.
        if let Some(after_fork) = fork_seq.checked_add(1) {
            prop_assert_eq!(
                frozen.event_decision(after_fork),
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
    fn prop_fork_recovery_state_machine_and_error_precedence(
        author in arb_id(),
        proof in arb_proof(),
        removal in arb_removal(),
        new_key in arb_id(),
        second_key in arb_id(),
    ) {
        prop_assume!(new_key != proof.device_key_id);
        let forked_key = proof.device_key_id.clone();

        let mut rec = ForkRecovery::new(author.clone(), proof.clone());
        prop_assert_eq!(rec.author.as_str(), author.as_str());
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);
        prop_assert_eq!(rec.chain_state(), ChainState::FrozenAtFork { proof: proof.clone() });

        // Before removal, both a fresh key and the forked key fail with NotRemoved.
        prop_assert_eq!(
            rec.record_reenrolment(new_key.clone()),
            Err(ReenrolmentError::NotRemoved)
        );
        prop_assert_eq!(
            rec.record_reenrolment(forked_key.clone()),
            Err(ReenrolmentError::NotRemoved)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingRemoval);

        // Recording removal transitions to AwaitingReenrolment while chain stays frozen.
        rec.record_removal(removal.clone());
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);
        prop_assert_eq!(rec.removal.as_ref(), Some(&removal));
        prop_assert!(rec.chain_state().is_frozen());

        // After removal, re-enrolling with the forked key is refused with ForkedKey.
        prop_assert_eq!(
            rec.record_reenrolment(forked_key.clone()),
            Err(ReenrolmentError::ForkedKey)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::AwaitingReenrolment);

        // Re-enrolling under a distinct key completes recovery.
        prop_assert_eq!(rec.record_reenrolment(new_key.clone()), Ok(()));
        prop_assert_eq!(rec.step(), RecoveryStep::Recovered);
        prop_assert_eq!(
            &rec.reenrolment,
            &Some(Reenrolment {
                new_device_key_id: new_key,
            })
        );
        // The old forked chain remains frozen even after recovery completes.
        prop_assert_eq!(rec.chain_state(), ChainState::FrozenAtFork { proof });

        // Subsequent re-enrolments (whether forked key or new key) fail with AlreadyRecovered.
        prop_assert_eq!(
            rec.record_reenrolment(forked_key),
            Err(ReenrolmentError::AlreadyRecovered)
        );
        prop_assert_eq!(
            rec.record_reenrolment(second_key),
            Err(ReenrolmentError::AlreadyRecovered)
        );
        prop_assert_eq!(rec.step(), RecoveryStep::Recovered);
    }

    #[test]
    fn prop_serde_round_trip_across_all_recovery_steps_and_skip_none(
        author in arb_id(),
        proof in arb_proof(),
        removal in arb_removal(),
        new_key in arb_id(),
    ) {
        prop_assume!(new_key != proof.device_key_id);

        // Step 1: AwaitingRemoval omits optional fields when serialized.
        let mut rec = ForkRecovery::new(author, proof.clone());
        let Ok(json_1) = serde_json::to_string(&rec) else {
            return Err(TestCaseError::fail("serialize step 1 failed"));
        };
        prop_assert!(!json_1.contains("\"removal\""));
        prop_assert!(!json_1.contains("\"reenrolment\""));
        let Ok(back_1) = serde_json::from_str::<ForkRecovery>(&json_1) else {
            return Err(TestCaseError::fail("deserialize step 1 failed"));
        };
        prop_assert_eq!(&back_1, &rec);
        prop_assert_eq!(back_1.step(), RecoveryStep::AwaitingRemoval);

        // Step 2: AwaitingReenrolment includes removal, omits reenrolment.
        rec.record_removal(removal);
        let Ok(json_2) = serde_json::to_string(&rec) else {
            return Err(TestCaseError::fail("serialize step 2 failed"));
        };
        prop_assert!(json_2.contains("\"removal\""));
        prop_assert!(!json_2.contains("\"reenrolment\""));
        let Ok(back_2) = serde_json::from_str::<ForkRecovery>(&json_2) else {
            return Err(TestCaseError::fail("deserialize step 2 failed"));
        };
        prop_assert_eq!(&back_2, &rec);
        prop_assert_eq!(back_2.step(), RecoveryStep::AwaitingReenrolment);

        // Step 3: Recovered includes both fields and round-trips identically.
        prop_assert_eq!(rec.record_reenrolment(new_key), Ok(()));
        let Ok(json_3) = serde_json::to_string(&rec) else {
            return Err(TestCaseError::fail("serialize step 3 failed"));
        };
        let Ok(back_3) = serde_json::from_str::<ForkRecovery>(&json_3) else {
            return Err(TestCaseError::fail("deserialize step 3 failed"));
        };
        prop_assert_eq!(&back_3, &rec);
        prop_assert_eq!(back_3.step(), RecoveryStep::Recovered);

        // ChainState round-trip for both Active and FrozenAtFork.
        for state in [ChainState::Active, ChainState::FrozenAtFork { proof }] {
            let Ok(s_json) = serde_json::to_string(&state) else {
                return Err(TestCaseError::fail("serialize ChainState failed"));
            };
            let Ok(s_back) = serde_json::from_str::<ChainState>(&s_json) else {
                return Err(TestCaseError::fail("deserialize ChainState failed"));
            };
            prop_assert_eq!(s_back, state);
        }
    }

    #[test]
    fn prop_deny_unknown_fields_rejects_extra_keys(
        author in arb_id(),
        proof in arb_proof(),
        removal in arb_removal(),
        new_key in arb_id(),
        extra_key in "extra_[a-z]{1,10}",
    ) {
        prop_assume!(new_key != proof.device_key_id);

        let Ok(mut proof_val) = serde_json::to_value(&proof) else {
            return Err(TestCaseError::fail("to_value ForkProof failed"));
        };
        if let Some(obj) = proof_val.as_object_mut() {
            obj.insert(extra_key.clone(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<ForkProof>(proof_val).is_err());

        let Ok(mut rem_val) = serde_json::to_value(&removal) else {
            return Err(TestCaseError::fail("to_value ManagerRemoval failed"));
        };
        if let Some(obj) = rem_val.as_object_mut() {
            obj.insert(extra_key.clone(), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<ManagerRemoval>(rem_val).is_err());

        let reenrol = Reenrolment {
            new_device_key_id: new_key.clone(),
        };
        let Ok(mut reen_val) = serde_json::to_value(&reenrol) else {
            return Err(TestCaseError::fail("to_value Reenrolment failed"));
        };
        if let Some(obj) = reen_val.as_object_mut() {
            obj.insert(extra_key.clone(), serde_json::json!("x"));
        }
        prop_assert!(serde_json::from_value::<Reenrolment>(reen_val).is_err());

        let mut rec = ForkRecovery::new(author, proof);
        rec.record_removal(removal);
        prop_assert_eq!(rec.record_reenrolment(new_key), Ok(()));
        let Ok(mut rec_val) = serde_json::to_value(&rec) else {
            return Err(TestCaseError::fail("to_value ForkRecovery failed"));
        };
        if let Some(obj) = rec_val.as_object_mut() {
            obj.insert(extra_key, serde_json::json!(0));
        }
        prop_assert!(serde_json::from_value::<ForkRecovery>(rec_val).is_err());
    }
}
