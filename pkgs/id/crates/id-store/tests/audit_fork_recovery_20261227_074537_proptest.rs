//! Complementary property-based audit tests for `id_store::fork_recovery`.
//!
//! Focuses on properties not covered by baseline unit/property suites:
//! - Monotonicity and `u64` boundary extremes (`0`, `1`, `u64::MAX - 1`, `u64::MAX`)
//!   for `ChainState::event_decision`.
//! - Model-based command-sequence testing over arbitrary interleavings of
//!   `record_removal`, `record_reenrolment`, and `chain_state` queries, including
//!   exact error precedence (`AlreadyRecovered` > `NotRemoved` > `ForkedKey`).
//! - Serde wire-format contracts: `skip_serializing_if = "Option::is_none"` key
//!   omission, `#[serde(default)]` minimal deserialization, `deny_unknown_fields`
//!   across all five serializable types, and characterization of deserialized
//!   `removal: None, reenrolment: Some(_)` records.
//! - `Clone`, `PartialEq`/`Eq`, `Copy`, and `Debug` invariants across Unicode
//!   and empty-string payloads.

use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep, Reenrolment,
    ReenrolmentError,
};
use proptest::prelude::*;
use serde_json::{Map, Value};

fn arb_text() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "[a-zA-Z0-9_.:/-]{1,32}",
        "\\PC{0,24}",
    ]
}

fn arb_fork_seq() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0_u64),
        Just(1_u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn arb_fork_proof() -> impl Strategy<Value = ForkProof> {
    (
        arb_text(),
        arb_text(),
        arb_fork_seq(),
        arb_text(),
        arb_text(),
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
    (arb_text(), arb_text()).prop_map(|(issued_by, reason)| ManagerRemoval { issued_by, reason })
}

#[derive(Clone, Debug)]
enum RecoveryOp {
    RecordRemoval(ManagerRemoval),
    ReenrolForkedKey,
    ReenrolCandidate(String),
    QueryDecision(u64),
}

fn arb_recovery_op() -> impl Strategy<Value = RecoveryOp> {
    prop_oneof![
        arb_removal().prop_map(RecoveryOp::RecordRemoval),
        Just(RecoveryOp::ReenrolForkedKey),
        arb_text().prop_map(RecoveryOp::ReenrolCandidate),
        arb_fork_seq().prop_map(RecoveryOp::QueryDecision),
    ]
}

fn inject_unknown_field(value: &mut Value, field_name: &str) -> Result<(), TestCaseError> {
    let Some(obj) = value.as_object_mut() else {
        return Err(TestCaseError::fail("expected JSON object"));
    };
    obj.insert(field_name.to_owned(), Value::String("unexpected".to_owned()));
    Ok(())
}

proptest! {
    #[test]
    fn prop_chain_state_frozen_decision_monotonicity_and_u64_extremes(
        proof in arb_fork_proof(),
        seq_a in arb_fork_seq(),
        seq_b in arb_fork_seq(),
    ) {
        let active = ChainState::Active;
        prop_assert!(!active.is_frozen());
        prop_assert_eq!(active.event_decision(seq_a), ApplyDecision::Applied);
        prop_assert_eq!(active.event_decision(seq_b), ApplyDecision::Applied);

        let frozen = ChainState::FrozenAtFork {
            proof: proof.clone(),
        };
        prop_assert!(frozen.is_frozen());

        // Exact boundary checks at u64 extremes without overflow/underflow.
        prop_assert_eq!(frozen.event_decision(0), ApplyDecision::Applied);
        prop_assert_eq!(frozen.event_decision(proof.fork_seq), ApplyDecision::Applied);
        if proof.fork_seq > 0 {
            prop_assert_eq!(
                frozen.event_decision(proof.fork_seq - 1),
                ApplyDecision::Applied
            );
        }
        if proof.fork_seq < u64::MAX {
            prop_assert_eq!(
                frozen.event_decision(proof.fork_seq + 1),
                ApplyDecision::NotAppliedFrozen {
                    fork_seq: proof.fork_seq,
                }
            );
            prop_assert_eq!(
                frozen.event_decision(u64::MAX),
                ApplyDecision::NotAppliedFrozen {
                    fork_seq: proof.fork_seq,
                }
            );
        } else {
            prop_assert_eq!(frozen.event_decision(u64::MAX), ApplyDecision::Applied);
        }

        // Monotonicity: once frozen for low, any high >= low is also frozen.
        let (low, high) = if seq_a <= seq_b {
            (seq_a, seq_b)
        } else {
            (seq_b, seq_a)
        };
        let d_low = frozen.event_decision(low);
        let d_high = frozen.event_decision(high);
        if let ApplyDecision::NotAppliedFrozen { fork_seq } = d_low {
            prop_assert_eq!(d_high, ApplyDecision::NotAppliedFrozen { fork_seq });
        }
    }

    #[test]
    fn prop_arbitrary_command_sequence_state_machine_model(
        author in arb_text(),
        proof in arb_fork_proof(),
        ops in prop::collection::vec(arb_recovery_op(), 1..=24),
    ) {
        let mut recovery = ForkRecovery::new(author.clone(), proof.clone());
        let mut expected_removal: Option<ManagerRemoval> = None;
        let mut expected_reenrolment: Option<Reenrolment> = None;

        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingRemoval);
        prop_assert_eq!(
            recovery.chain_state(),
            ChainState::FrozenAtFork {
                proof: proof.clone(),
            }
        );

        for op in ops {
            match op {
                RecoveryOp::RecordRemoval(removal) => {
                    recovery.record_removal(removal.clone());
                    expected_removal = Some(removal);
                }
                RecoveryOp::ReenrolForkedKey => {
                    let result = recovery.record_reenrolment(proof.device_key_id.clone());
                    let expected_err = if expected_reenrolment.is_some() {
                        ReenrolmentError::AlreadyRecovered
                    } else if expected_removal.is_none() {
                        ReenrolmentError::NotRemoved
                    } else {
                        ReenrolmentError::ForkedKey
                    };
                    prop_assert_eq!(result, Err(expected_err));
                }
                RecoveryOp::ReenrolCandidate(candidate) => {
                    let result = recovery.record_reenrolment(candidate.clone());
                    if expected_reenrolment.is_some() {
                        prop_assert_eq!(result, Err(ReenrolmentError::AlreadyRecovered));
                    } else if expected_removal.is_none() {
                        prop_assert_eq!(result, Err(ReenrolmentError::NotRemoved));
                    } else if candidate == proof.device_key_id {
                        prop_assert_eq!(result, Err(ReenrolmentError::ForkedKey));
                    } else {
                        prop_assert_eq!(result, Ok(()));
                        expected_reenrolment = Some(Reenrolment {
                            new_device_key_id: candidate,
                        });
                    }
                }
                RecoveryOp::QueryDecision(seq) => {
                    let state = recovery.chain_state();
                    prop_assert!(state.is_frozen());
                    let expected_decision = if seq <= proof.fork_seq {
                        ApplyDecision::Applied
                    } else {
                        ApplyDecision::NotAppliedFrozen {
                            fork_seq: proof.fork_seq,
                        }
                    };
                    prop_assert_eq!(state.event_decision(seq), expected_decision);
                }
            }

            // Immutable core fields and derived state invariants after every op.
            prop_assert_eq!(&recovery.author, &author);
            prop_assert_eq!(&recovery.proof, &proof);
            prop_assert_eq!(&recovery.removal, &expected_removal);
            prop_assert_eq!(&recovery.reenrolment, &expected_reenrolment);

            let expected_step = match (&expected_removal, &expected_reenrolment) {
                (None, _) => RecoveryStep::AwaitingRemoval,
                (Some(_), None) => RecoveryStep::AwaitingReenrolment,
                (Some(_), Some(_)) => RecoveryStep::Recovered,
            };
            prop_assert_eq!(recovery.step(), expected_step);
            prop_assert!(recovery.chain_state().is_frozen());
        }
    }

    #[test]
    fn prop_serde_optional_field_omission_and_deny_unknown_fields_all_types(
        author in arb_text(),
        proof in arb_fork_proof(),
        removal in arb_removal(),
        new_key in arb_text(),
        extra_field in "[a-z][a-z0-9_]{0,12}",
    ) {
        prop_assume!(
            extra_field != "author"
                && extra_field != "proof"
                && extra_field != "removal"
                && extra_field != "reenrolment"
                && extra_field != "chain_id"
                && extra_field != "device_key_id"
                && extra_field != "fork_seq"
                && extra_field != "first_head"
                && extra_field != "second_head"
                && extra_field != "issued_by"
                && extra_field != "reason"
                && extra_field != "new_device_key_id"
                && extra_field != "Active"
                && extra_field != "FrozenAtFork"
        );

        // 1. Fresh ForkRecovery omits both optional keys on serialization.
        let mut rec = ForkRecovery::new(author.clone(), proof.clone());
        let Ok(fresh_val) = serde_json::to_value(&rec) else {
            return Err(TestCaseError::fail("failed to serialize fresh ForkRecovery"));
        };
        let Some(fresh_obj) = fresh_val.as_object() else {
            return Err(TestCaseError::fail("fresh ForkRecovery must serialize as object"));
        };
        prop_assert!(!fresh_obj.contains_key("removal"));
        prop_assert!(!fresh_obj.contains_key("reenrolment"));

        // Minimal JSON with only author + proof deserializes cleanly via #[serde(default)].
        let mut minimal = Map::new();
        minimal.insert("author".to_owned(), Value::String(author.clone()));
        let Ok(proof_val) = serde_json::to_value(&proof) else {
            return Err(TestCaseError::fail("failed to serialize ForkProof"));
        };
        minimal.insert("proof".to_owned(), proof_val.clone());
        let Ok(from_minimal) = serde_json::from_value::<ForkRecovery>(Value::Object(minimal)) else {
            return Err(TestCaseError::fail("failed to deserialize minimal ForkRecovery"));
        };
        prop_assert_eq!(&from_minimal, &rec);

        // 2. After removal only, "removal" is present and "reenrolment" is still omitted.
        rec.record_removal(removal.clone());
        let Ok(removed_val) = serde_json::to_value(&rec) else {
            return Err(TestCaseError::fail("failed to serialize removed ForkRecovery"));
        };
        let Some(removed_obj) = removed_val.as_object() else {
            return Err(TestCaseError::fail("removed ForkRecovery must serialize as object"));
        };
        prop_assert!(removed_obj.contains_key("removal"));
        prop_assert!(!removed_obj.contains_key("reenrolment"));

        // 3. deny_unknown_fields across ForkProof, ManagerRemoval, Reenrolment, ChainState, ForkRecovery.
        let mut bad_proof = proof_val;
        inject_unknown_field(&mut bad_proof, &extra_field)?;
        prop_assert!(serde_json::from_value::<ForkProof>(bad_proof).is_err());

        let Ok(mut bad_removal) = serde_json::to_value(&removal) else {
            return Err(TestCaseError::fail("failed to serialize ManagerRemoval"));
        };
        inject_unknown_field(&mut bad_removal, &extra_field)?;
        prop_assert!(serde_json::from_value::<ManagerRemoval>(bad_removal).is_err());

        let reenrol = Reenrolment {
            new_device_key_id: new_key.clone(),
        };
        let Ok(mut bad_reenrol) = serde_json::to_value(&reenrol) else {
            return Err(TestCaseError::fail("failed to serialize Reenrolment"));
        };
        inject_unknown_field(&mut bad_reenrol, &extra_field)?;
        prop_assert!(serde_json::from_value::<Reenrolment>(bad_reenrol).is_err());

        let frozen = ChainState::FrozenAtFork {
            proof: proof.clone(),
        };
        let Ok(frozen_json) = serde_json::to_string(&frozen) else {
            return Err(TestCaseError::fail("failed to serialize ChainState"));
        };
        let Ok(frozen_back) = serde_json::from_str::<ChainState>(&frozen_json) else {
            return Err(TestCaseError::fail("failed to deserialize ChainState"));
        };
        prop_assert_eq!(frozen_back, frozen);

        let Ok(mut bad_chain) = serde_json::to_value(&ChainState::FrozenAtFork {
            proof: proof.clone(),
        }) else {
            return Err(TestCaseError::fail("failed to serialize ChainState value"));
        };
        if let Some(inner) = bad_chain.get_mut("FrozenAtFork") {
            inject_unknown_field(inner, &extra_field)?;
            prop_assert!(serde_json::from_value::<ChainState>(bad_chain).is_err());
        }

        let mut bad_rec = removed_val;
        inject_unknown_field(&mut bad_rec, &extra_field)?;
        prop_assert!(serde_json::from_value::<ForkRecovery>(bad_rec).is_err());

        // 4. Characterize deserialized inconsistent state (removal: None, reenrolment: Some).
        let inconsistent = ForkRecovery {
            author,
            proof,
            removal: None,
            reenrolment: Some(Reenrolment {
                new_device_key_id: new_key.clone(),
            }),
        };
        let Ok(inconsistent_json) = serde_json::to_string(&inconsistent) else {
            return Err(TestCaseError::fail("failed to serialize inconsistent ForkRecovery"));
        };
        let Ok(mut inconsistent_back) = serde_json::from_str::<ForkRecovery>(&inconsistent_json) else {
            return Err(TestCaseError::fail("failed to deserialize inconsistent ForkRecovery"));
        };
        prop_assert_eq!(inconsistent_back.step(), RecoveryStep::AwaitingRemoval);
        prop_assert_eq!(
            inconsistent_back.record_reenrolment(new_key),
            Err(ReenrolmentError::AlreadyRecovered)
        );
    }

    #[test]
    fn prop_clone_eq_and_debug_invariants(
        author in arb_text(),
        proof in arb_fork_proof(),
        removal in arb_removal(),
        candidate_key in arb_text(),
    ) {
        let mut rec = ForkRecovery::new(author, proof.clone());
        let cloned_fresh = rec.clone();
        prop_assert_eq!(&rec, &cloned_fresh);
        prop_assert!(!format!("{rec:?}").is_empty(), "expected the asserted condition to hold");

        rec.record_removal(removal);
        prop_assert_ne!(&rec, &cloned_fresh);
        let cloned_removed = rec.clone();
        prop_assert_eq!(&rec, &cloned_removed);

        if candidate_key != proof.device_key_id {
            prop_assert_eq!(rec.record_reenrolment(candidate_key), Ok(()));
            prop_assert_ne!(&rec, &cloned_removed);
            prop_assert_eq!(rec.step(), RecoveryStep::Recovered);
            prop_assert!(!format!("{rec:?}").is_empty(), "expected the asserted condition to hold");
        }

        // Copy + Eq + Debug checks for lightweight enums.
        let decision = rec.chain_state().event_decision(proof.fork_seq);
        let decision_copy = decision;
        prop_assert_eq!(decision, decision_copy);
        prop_assert!(!format!("{decision:?}").is_empty(), "expected the asserted condition to hold");

        let step = rec.step();
        let step_copy = step;
        prop_assert_eq!(step, step_copy);
        prop_assert!(!format!("{step:?}").is_empty(), "expected the asserted condition to hold");

        let err = ReenrolmentError::ForkedKey;
        let err_copy = err;
        prop_assert_eq!(err, err_copy);
        prop_assert!(!format!("{err:?}").is_empty(), "expected the asserted condition to hold");
    }
}
