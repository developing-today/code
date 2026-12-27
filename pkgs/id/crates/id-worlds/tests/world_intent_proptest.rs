//! Property-based integration tests for `id_worlds::world_intent` (Refs #20785).

#![allow(missing_docs)]

use id_worlds::world_intent::{
    Blending, Channel, EntityConfig, INTENT_VERSION, IntentDoc, IntentRefusal, IntentResolver,
    IntentResolverCheckpoint, IntentResolverCheckpointError, IntentSource, OnMissing, Superseded,
    SupersededIntent,
};
use proptest::prelude::*;
use serde_json::json;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn action_strategy() -> impl Strategy<Value = serde_json::Value> {
    prop_oneof![
        any::<i32>().prop_map(|dx| json!({ "move": dx })),
        "[a-z]{1,8}".prop_map(|verb| json!({ "verb": verb })),
        any::<bool>().prop_map(|flag| json!(flag)),
    ]
}

fn channel_strategy() -> impl Strategy<Value = Channel> {
    prop_oneof![Just(Channel::Human), Just(Channel::Function)]
}

fn blending_strategy() -> impl Strategy<Value = Blending> {
    prop_oneof![Just(Blending::HumanWins), Just(Blending::DelegateWins)]
}

fn on_missing_strategy() -> impl Strategy<Value = OnMissing> {
    prop_oneof![Just(OnMissing::Repeat), Just(OnMissing::Hold)]
}

proptest! {
    #[test]
    fn submit_doc_validation_precedence(
        open_tick in 1u64..10_000,
        entity in ident_strategy(),
        owner in ident_strategy(),
        other_owner in ident_strategy(),
        bad_version in 0u32..10,
        action in action_strategy(),
    ) {
        prop_assume!(owner != other_owner);
        prop_assume!(bad_version != INTENT_VERSION);

        let mut resolver = IntentResolver::new(open_tick);
        resolver.configure(
            entity.clone(),
            EntityConfig {
                owner: owner.clone(),
                blending: Blending::HumanWins,
                on_missing: OnMissing::Repeat,
            },
        );

        // Bad intent_version is Malformed even if tick is late or owner differs.
        let bad_ver_doc = IntentDoc {
            intent_version: bad_version,
            tick: open_tick.saturating_sub(1),
            entity: entity.clone(),
            action: action.clone(),
            expires_tick: open_tick.saturating_sub(1),
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, &other_owner, bad_ver_doc),
            Err(IntentRefusal::Malformed)
        );

        // Mismatched expires_tick is Malformed.
        let bad_expiry_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: entity.clone(),
            action: action.clone(),
            expires_tick: open_tick.saturating_add(1),
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, &owner, bad_expiry_doc),
            Err(IntentRefusal::Malformed)
        );

        // Past tick is Late.
        let late_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick - 1,
            entity: entity.clone(),
            action: action.clone(),
            expires_tick: open_tick - 1,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, &owner, late_doc),
            Err(IntentRefusal::Late)
        );

        // Future tick is Malformed.
        let future_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick + 1,
            entity: entity.clone(),
            action: action.clone(),
            expires_tick: open_tick + 1,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Function, &owner, future_doc),
            Err(IntentRefusal::Malformed)
        );

        // Wrong submitter is EntityNotOwned.
        let wrong_owner_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: entity.clone(),
            action: action.clone(),
            expires_tick: open_tick,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, &other_owner, wrong_owner_doc),
            Err(IntentRefusal::EntityNotOwned)
        );

        // Valid doc succeeds.
        let valid_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity,
            action,
            expires_tick: open_tick,
        };
        prop_assert_eq!(resolver.submit_doc(Channel::Human, &owner, valid_doc), Ok(()));
    }

    #[test]
    fn blending_and_superseded_invariants(
        open_tick in 0u64..10_000,
        entity in ident_strategy(),
        owner in ident_strategy(),
        blending in blending_strategy(),
        human_action in action_strategy(),
        fn_action in action_strategy(),
    ) {
        let mut resolver = IntentResolver::new(open_tick);
        resolver.configure(
            entity.clone(),
            EntityConfig {
                owner: owner.clone(),
                blending,
                on_missing: OnMissing::Repeat,
            },
        );

        let h_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: entity.clone(),
            action: human_action.clone(),
            expires_tick: open_tick,
        };
        let f_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: entity.clone(),
            action: fn_action.clone(),
            expires_tick: open_tick,
        };
        prop_assert_eq!(resolver.submit_doc(Channel::Human, &owner, h_doc), Ok(()));
        prop_assert_eq!(resolver.submit_doc(Channel::Function, &owner, f_doc), Ok(()));

        let resolved = resolver.close();
        prop_assert_eq!(resolved.tick_id, open_tick);
        prop_assert_eq!(resolved.intent_version, INTENT_VERSION);
        prop_assert_eq!(resolver.open_tick(), open_tick.saturating_add(1));
        prop_assert_eq!(resolved.effective.len(), 1);

        let eff = &resolved.effective[0];
        prop_assert_eq!(&eff.entity, &entity);
        match blending {
            Blending::HumanWins => {
                prop_assert_eq!(eff.source, IntentSource::Human);
                prop_assert_eq!(eff.action.as_ref(), Some(&human_action));
                prop_assert_eq!(
                    eff.superseded.as_ref(),
                    Some(&SupersededIntent {
                        action: fn_action,
                        source: Superseded::SupersededByHuman,
                    })
                );
                prop_assert_eq!(resolver.last_action(&entity), Some(&human_action));
            }
            Blending::DelegateWins => {
                prop_assert_eq!(eff.source, IntentSource::Function);
                prop_assert_eq!(eff.action.as_ref(), Some(&fn_action));
                prop_assert_eq!(
                    eff.superseded.as_ref(),
                    Some(&SupersededIntent {
                        action: human_action,
                        source: Superseded::SupersededByDelegate,
                    })
                );
                prop_assert_eq!(resolver.last_action(&entity), Some(&fn_action));
            }
        }
    }

    #[test]
    fn fallback_chain_repeat_hold_and_none(
        open_tick in 0u64..10_000,
        entity in ident_strategy(),
        owner in ident_strategy(),
        on_missing in on_missing_strategy(),
        channel in channel_strategy(),
        action in action_strategy(),
    ) {
        let mut resolver = IntentResolver::new(open_tick);
        resolver.configure(
            entity.clone(),
            EntityConfig {
                owner: owner.clone(),
                blending: Blending::HumanWins,
                on_missing,
            },
        );

        // First empty tick: no prior action exists.
        let tick0 = resolver.close();
        prop_assert_eq!(tick0.effective.len(), 1);
        let eff0 = &tick0.effective[0];
        prop_assert_eq!(eff0.action.as_ref(), None);
        prop_assert_eq!(eff0.superseded.as_ref(), None);
        match on_missing {
            OnMissing::Hold => prop_assert_eq!(eff0.source, IntentSource::FallbackHold),
            OnMissing::Repeat => prop_assert_eq!(eff0.source, IntentSource::FallbackNone),
        }

        // Submit on the second tick to establish `last_action`.
        let tick1_id = resolver.open_tick();
        let doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: tick1_id,
            entity: entity.clone(),
            action: action.clone(),
            expires_tick: tick1_id,
        };
        prop_assert_eq!(resolver.submit_doc(channel, &owner, doc), Ok(()));
        let _tick1 = resolver.close();
        prop_assert_eq!(resolver.last_action(&entity), Some(&action));

        // Third tick empty: Repeat replays `action`, Hold yields None.
        let tick2 = resolver.close();
        prop_assert_eq!(tick2.effective.len(), 1);
        let eff2 = &tick2.effective[0];
        prop_assert_eq!(eff2.superseded.as_ref(), None);
        match on_missing {
            OnMissing::Hold => {
                prop_assert_eq!(eff2.source, IntentSource::FallbackHold);
                prop_assert_eq!(eff2.action.as_ref(), None);
            }
            OnMissing::Repeat => {
                prop_assert_eq!(eff2.source, IntentSource::FallbackRepeat);
                prop_assert_eq!(eff2.action.as_ref(), Some(&action));
            }
        }
    }

    #[test]
    fn resubmission_replaces_slot_and_remove_clears_state(
        open_tick in 0u64..10_000,
        entity in ident_strategy(),
        owner in ident_strategy(),
        channel in channel_strategy(),
        first_action in action_strategy(),
        second_action in action_strategy(),
    ) {
        let mut resolver = IntentResolver::new(open_tick);
        resolver.configure(
            entity.clone(),
            EntityConfig {
                owner: owner.clone(),
                blending: Blending::HumanWins,
                on_missing: OnMissing::Repeat,
            },
        );

        let d1 = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: entity.clone(),
            action: first_action,
            expires_tick: open_tick,
        };
        let d2 = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: entity.clone(),
            action: second_action.clone(),
            expires_tick: open_tick,
        };
        prop_assert_eq!(resolver.submit_doc(channel, &owner, d1), Ok(()));
        prop_assert_eq!(resolver.submit_doc(channel, &owner, d2), Ok(()));

        let tick = resolver.close();
        prop_assert_eq!(tick.effective.len(), 1);
        prop_assert_eq!(tick.effective[0].action.as_ref(), Some(&second_action));
        prop_assert_eq!(resolver.last_action(&entity), Some(&second_action));

        // Remove clears config, pending slots, and remembered last_action.
        resolver.remove(&entity);
        prop_assert_eq!(resolver.last_action(&entity), None);
        let next_tick = resolver.open_tick();
        let after_remove = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: next_tick,
            entity: entity.clone(),
            action: second_action,
            expires_tick: next_tick,
        };
        prop_assert_eq!(
            resolver.submit_doc(channel, &owner, after_remove),
            Err(IntentRefusal::EntityNotOwned)
        );
        let empty_tick = resolver.close();
        prop_assert!(empty_tick.effective.is_empty());
    }

    #[test]
    fn checkpoint_json_roundtrip_and_tamper_rejection(
        open_tick in 0u64..10_000,
        entity in ident_strategy(),
        ghost in ident_strategy(),
        owner in ident_strategy(),
        action in action_strategy(),
        pending in action_strategy(),
    ) {
        prop_assume!(entity != ghost);

        let mut resolver = IntentResolver::new(open_tick);
        resolver.configure(
            entity.clone(),
            EntityConfig {
                owner: owner.clone(),
                blending: Blending::HumanWins,
                on_missing: OnMissing::Repeat,
            },
        );
        let first_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: entity.clone(),
            action: action.clone(),
            expires_tick: open_tick,
        };
        prop_assert_eq!(resolver.submit_doc(Channel::Human, &owner, first_doc), Ok(()));
        let _ = resolver.close();

        let next_tick = resolver.open_tick();
        let pending_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: next_tick,
            entity: entity.clone(),
            action: pending.clone(),
            expires_tick: next_tick,
        };
        prop_assert_eq!(resolver.submit_doc(Channel::Function, &owner, pending_doc), Ok(()));

        let checkpoint = resolver.checkpoint();
        let encoded = match serde_json::to_vec(&checkpoint) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode checkpoint: {err}"))),
        };
        let decoded: IntentResolverCheckpoint = match serde_json::from_slice(&encoded) {
            Ok(cp) => cp,
            Err(err) => return Err(TestCaseError::fail(format!("decode checkpoint: {err}"))),
        };
        prop_assert_eq!(decoded.clone(), checkpoint);

        let mut restored = match IntentResolver::from_checkpoint(decoded) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("restore checkpoint: {err}"))),
        };
        prop_assert_eq!(restored.open_tick(), resolver.open_tick());
        prop_assert_eq!(restored.last_action(&entity), Some(&action));
        prop_assert_eq!(restored.close(), resolver.close());

        // Unknown slot entity must be rejected.
        let bad_slot_json = json!({
            "entities": {},
            "open": open_tick,
            "slots": [{ "entity": ghost, "channel": "human", "action": pending }],
            "last": {}
        });
        let bad_slot_cp: IntentResolverCheckpoint = match serde_json::from_value(bad_slot_json) {
            Ok(cp) => cp,
            Err(err) => return Err(TestCaseError::fail(format!("parse bad_slot_cp: {err}"))),
        };
        prop_assert_eq!(
            IntentResolver::from_checkpoint(bad_slot_cp).err(),
            Some(IntentResolverCheckpointError::UnknownSlotEntity { entity: ghost.clone() })
        );

        // Duplicate slot must be rejected.
        let dup_slot_json = json!({
            "entities": {
                entity.clone(): { "owner": owner, "blending": "human_wins", "on_missing": "repeat" }
            },
            "open": open_tick,
            "slots": [
                { "entity": entity.clone(), "channel": "human", "action": action.clone() },
                { "entity": entity.clone(), "channel": "human", "action": action.clone() }
            ],
            "last": {}
        });
        let dup_slot_cp: IntentResolverCheckpoint = match serde_json::from_value(dup_slot_json) {
            Ok(cp) => cp,
            Err(err) => return Err(TestCaseError::fail(format!("parse dup_slot_cp: {err}"))),
        };
        prop_assert_eq!(
            IntentResolver::from_checkpoint(dup_slot_cp).err(),
            Some(IntentResolverCheckpointError::DuplicateSlot {
                entity: entity.clone(),
                channel: Channel::Human,
            })
        );

        // Unknown last entity must be rejected.
        let bad_last_json = json!({
            "entities": {},
            "open": open_tick,
            "slots": [],
            "last": { ghost.clone(): action }
        });
        let bad_last_cp: IntentResolverCheckpoint = match serde_json::from_value(bad_last_json) {
            Ok(cp) => cp,
            Err(err) => return Err(TestCaseError::fail(format!("parse bad_last_cp: {err}"))),
        };
        prop_assert_eq!(
            IntentResolver::from_checkpoint(bad_last_cp).err(),
            Some(IntentResolverCheckpointError::UnknownLastEntity { entity: ghost })
        );
    }

    #[test]
    fn intent_doc_deny_unknown_fields_rejects_extra_keys(
        open_tick in 0u64..10_000,
        entity in ident_strategy(),
        owner in ident_strategy(),
        extra_key in "[a-z]{3,10}",
    ) {
        prop_assume!(
            extra_key != "intent_version"
                && extra_key != "tick"
                && extra_key != "entity"
                && extra_key != "action"
                && extra_key != "expires_tick"
        );

        let mut resolver = IntentResolver::new(open_tick);
        resolver.configure(
            entity.clone(),
            EntityConfig {
                owner: owner.clone(),
                blending: Blending::HumanWins,
                on_missing: OnMissing::Hold,
            },
        );

        let mut map = serde_json::Map::new();
        map.insert("intent_version".to_owned(), json!(INTENT_VERSION));
        map.insert("tick".to_owned(), json!(open_tick));
        map.insert("entity".to_owned(), json!(entity));
        map.insert("action".to_owned(), json!(1));
        map.insert("expires_tick".to_owned(), json!(open_tick));
        map.insert(extra_key, json!(true));
        let payload = match serde_json::to_vec(&serde_json::Value::Object(map)) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode payload: {err}"))),
        };

        prop_assert_eq!(
            resolver.submit(Channel::Human, &owner, &payload),
            Err(IntentRefusal::Malformed)
        );
    }
}
