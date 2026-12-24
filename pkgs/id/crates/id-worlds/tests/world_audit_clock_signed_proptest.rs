//! Property-based tests for `world::audit`, `world::clock`, and `world::signed`
//! (`id-worlds`, Refs #20785).

use std::collections::BTreeSet;
use std::time::Duration;

use id_worlds::chain::ChainError;
use id_worlds::world::signed::{MoveChain, sign_move, world_group};
use id_worlds::world::{
    AuditRecord, Clock, ManualClock, WorldAuditLog, export_otlp_json, replay_grants,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_.-]{0,15}".prop_map(String::from)
}

fn make_record(action: &str, outcome: &str, parameters: serde_json::Value) -> AuditRecord {
    AuditRecord {
        schema_version: 2,
        timestamp_ms: 1_700_000_000_000,
        world_id: "w-audit".to_owned(),
        actor: "operator".to_owned(),
        action: action.to_owned(),
        parameters,
        outcome: outcome.to_owned(),
        target: "w-audit".to_owned(),
        correlation_id: "corr:1".to_owned(),
    }
}

#[derive(Clone, Debug)]
enum GrantOp {
    FirstUseGrant(String),
    AllowedUse(String),
    UpdateCaps {
        accepted: bool,
        grant: Vec<String>,
        revoke: Vec<String>,
    },
    SetCeiling {
        accepted: bool,
        ceiling: Vec<String>,
    },
}

fn arb_grant_op() -> impl Strategy<Value = GrantOp> {
    prop_oneof![
        arb_id().prop_map(GrantOp::FirstUseGrant),
        arb_id().prop_map(GrantOp::AllowedUse),
        (
            any::<bool>(),
            prop::collection::vec(arb_id(), 0..=3),
            prop::collection::vec(arb_id(), 0..=3),
        )
            .prop_map(|(accepted, grant, revoke)| GrantOp::UpdateCaps {
                accepted,
                grant,
                revoke,
            }),
        (any::<bool>(), prop::collection::vec(arb_id(), 0..=4)).prop_map(
            |(accepted, ceiling)| GrantOp::SetCeiling { accepted, ceiling }
        ),
    ]
}

proptest! {
    #[test]
    fn replay_grants_matches_reference_model_and_ignores_allowed_or_rejected(
        ops in prop::collection::vec(arb_grant_op(), 0..=24),
    ) {
        let mut records = Vec::new();
        let mut expected_granted = BTreeSet::new();
        let mut expected_ceiling: Option<BTreeSet<String>> = None;

        for op in ops {
            match op {
                GrantOp::FirstUseGrant(cap) => {
                    expected_granted.insert(cap.clone());
                    records.push(make_record(
                        "provider_use",
                        "first_use_grant",
                        serde_json::json!({ "capability": cap }),
                    ));
                }
                GrantOp::AllowedUse(cap) => {
                    // Allowed provider_use must never mutate grants (#10828).
                    records.push(make_record(
                        "provider_use",
                        "allowed",
                        serde_json::json!({ "capability": cap }),
                    ));
                }
                GrantOp::UpdateCaps {
                    accepted,
                    grant,
                    revoke,
                } => {
                    let outcome = if accepted { "accepted" } else { "refused" };
                    if accepted {
                        for r in &revoke {
                            expected_granted.remove(r);
                        }
                        for g in &grant {
                            expected_granted.insert(g.clone());
                        }
                    }
                    records.push(make_record(
                        "UpdateCaps",
                        outcome,
                        serde_json::json!({ "grant": grant, "revoke": revoke }),
                    ));
                }
                GrantOp::SetCeiling { accepted, ceiling } => {
                    let outcome = if accepted { "accepted" } else { "denied" };
                    if accepted {
                        expected_ceiling = Some(ceiling.iter().cloned().collect());
                    }
                    records.push(make_record(
                        "SetCapsCeiling",
                        outcome,
                        serde_json::json!({ "ceiling": ceiling }),
                    ));
                }
            }
        }

        let replayed = replay_grants(&records);
        prop_assert_eq!(replayed.granted, expected_granted);
        prop_assert_eq!(replayed.ceiling, expected_ceiling);

        // WorldAuditLog preserves order and JSONL line count, and OTLP export has 1:1 log records.
        let log = WorldAuditLog::new();
        for rec in &records {
            log.record(rec.clone());
        }
        prop_assert_eq!(log.len(), records.len());
        prop_assert_eq!(log.is_empty(), records.is_empty());
        let jsonl = log.to_jsonl();
        prop_assert_eq!(jsonl.lines().count(), records.len());

        let otlp = export_otlp_json(&records);
        let otlp_len = otlp["resourceLogs"][0]["scopeLogs"][0]["logRecords"]
            .as_array()
            .map_or(0, Vec::len);
        prop_assert_eq!(otlp_len, records.len());
    }

    #[test]
    fn manual_clock_monotonic_coupled_advance(
        epoch_ms in 0_u64..=1_000_000_000_000_u64,
        steps in prop::collection::vec(0_u64..=86_400_000_u64, 1..=16),
    ) {
        let clock = ManualClock::new(epoch_ms);
        let base_instant = clock.now_instant();
        prop_assert_eq!(clock.now_ms(), epoch_ms);

        let mut total_ms: u64 = 0;
        for delta in steps {
            let prev_ms = clock.now_ms();
            let prev_inst = clock.now_instant();
            clock.advance(delta);
            total_ms = total_ms.saturating_add(delta);

            let cur_ms = clock.now_ms();
            let cur_inst = clock.now_instant();
            prop_assert!(cur_ms >= prev_ms);
            prop_assert!(cur_inst >= prev_inst);
            prop_assert_eq!(cur_ms, epoch_ms.saturating_add(total_ms));
            prop_assert_eq!(cur_inst.duration_since(base_instant), Duration::from_millis(total_ms));
        }
    }

    #[test]
    fn move_chain_sequential_verify_and_cross_world_or_tamper_rejection(
        world_id in arb_id(),
        other_world_id in arb_id(),
        secret in any::<[u8; 32]>(),
        other_secret in any::<[u8; 32]>(),
        moves in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=64), 1..=8),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let author = *key.verifying_key().as_bytes();
        let other_key = SigningKey::from_bytes(&other_secret);
        let other_author = *other_key.verifying_key().as_bytes();

        // world_group is deterministic.
        prop_assert_eq!(world_group(&world_id), world_group(&world_id));

        // Blank world_id and empty input are always refused.
        prop_assert!(matches!(
            sign_move(&key, "   ", 0, None, b"ok"),
            Err(ChainError::BlankWorldId)
        ));
        prop_assert!(matches!(
            sign_move(&key, &world_id, 0, None, b""),
            Err(ChainError::EmptyInput)
        ));

        let mut chain = MoveChain::new();
        for (idx, payload) in moves.iter().enumerate() {
            let expected_seq = u32::try_from(idx).unwrap_or(u32::MAX);
            prop_assert_eq!(chain.next_seq(), expected_seq);

            let event = match sign_move(&key, &world_id, chain.next_seq(), chain.frontier(), payload) {
                Ok(ev) => ev,
                Err(err) => return Err(TestCaseError::fail(format!("sign_move failed: {err}"))),
            };

            // Wrong world_id must fail without advancing the chain.
            if other_world_id != world_id {
                prop_assert!(chain.verify(&event.bytes, &other_world_id, payload, &author).is_err());
            }

            // Wrong author must fail without advancing the chain.
            if other_author != author {
                prop_assert!(chain.verify(&event.bytes, &world_id, payload, &other_author).is_err());
            }

            // Mismatched input payload must fail without advancing the chain.
            let mut wrong_input = payload.clone();
            wrong_input[0] ^= 0xFF;
            prop_assert!(chain.verify(&event.bytes, &world_id, &wrong_input, &author).is_err());

            // Valid verify_and_accept advances next_seq by 1 and updates frontier.
            let accepted = match chain.verify_and_accept(&event.bytes, &world_id, payload, &author) {
                Ok(ev) => ev,
                Err(err) => return Err(TestCaseError::fail(format!("verify_and_accept failed: {err}"))),
            };
            prop_assert_eq!(chain.next_seq(), expected_seq + 1);
            prop_assert!(chain.frontier().is_some());

            // Replaying the already-accepted move must fail.
            prop_assert!(chain.verify(&accepted.bytes, &world_id, payload, &author).is_err());
        }
    }
}
