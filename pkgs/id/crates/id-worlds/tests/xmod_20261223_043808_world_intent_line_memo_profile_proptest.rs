//! Cross-module property-based integration tests spanning `world_intent`,
//! `world_line`, `world_memo`, and `world_profile` (audit run `20261223-043808`).
//!
//! Exercises intent blending, refusal rules, and checkpoint round-trips,
//! strict ASCII-space command grammar parsing, pure-call memo eligibility,
//! author/server scope isolation, and LRU budget enforcement, plus `Rich`
//! replica convergence, bounded prefetch eviction, and immutable asset locks.

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_PREFETCH_CABINETS, MAX_PREFETCH_ROOMS, PrefetchHint,
    RichReplicaEnvelope,
};
use id_worlds::world_cache::CacheScope;
use id_worlds::world_intent::{
    Blending, Channel, EntityConfig, INTENT_VERSION, IntentDoc, IntentRefusal, IntentResolver,
    IntentSource, OnMissing, Superseded,
};
use id_worlds::world_line::{WorldLine, parse_line};
use id_worlds::world_memo::{
    MemoEligibility, MemoKeyInput, MemoLookup, MemoStoreOutcome, MemoValue, PureCallMemo,
    content_hash, memo_key,
};
use id_worlds::world_profile::{RichReplicaTracker, WorldProfileError};
use proptest::prelude::*;
use serde_json::json;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,10}"
}

fn arb_blending() -> impl Strategy<Value = Blending> {
    prop_oneof![Just(Blending::HumanWins), Just(Blending::DelegateWins)]
}

fn arb_on_missing() -> impl Strategy<Value = OnMissing> {
    prop_oneof![Just(OnMissing::Repeat), Just(OnMissing::Hold)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_intent_blending_checkpoint_and_world_line_grammar(
        entity in arb_id(),
        owner in arb_id(),
        other_user in arb_id(),
        open_tick in 1_u64..10_000_u64,
        blending in arb_blending(),
        on_missing in arb_on_missing(),
        human_val in -100_i64..100_i64,
        fn_val in -100_i64..100_i64,
        log_secs in 1_u64..3_600_u64,
    ) {
        prop_assume!(owner != other_user);

        let mut resolver = IntentResolver::new(open_tick);
        resolver.configure(
            entity.clone(),
            EntityConfig {
                owner: owner.clone(),
                blending,
                on_missing,
            },
        );

        // Wrong owner must be refused with EntityNotOwned.
        let wrong_owner_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: entity.clone(),
            action: json!({ "move": human_val }),
            expires_tick: open_tick,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, &other_user, wrong_owner_doc),
            Err(IntentRefusal::EntityNotOwned)
        );

        // Past tick is Late; future tick or mismatched expires_tick is Malformed.
        let late_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick - 1,
            entity: entity.clone(),
            action: json!({ "move": human_val }),
            expires_tick: open_tick - 1,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, &owner, late_doc),
            Err(IntentRefusal::Late)
        );
        let bad_expiry_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: entity.clone(),
            action: json!({ "move": human_val }),
            expires_tick: open_tick + 1,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, &owner, bad_expiry_doc),
            Err(IntentRefusal::Malformed)
        );

        // Submit both channels for the open tick.
        let human_action = json!({ "move": human_val });
        let fn_action = json!({ "move": fn_val });
        let human_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: entity.clone(),
            action: human_action.clone(),
            expires_tick: open_tick,
        };
        let fn_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: open_tick,
            entity: entity.clone(),
            action: fn_action.clone(),
            expires_tick: open_tick,
        };
        prop_assert_eq!(resolver.submit_doc(Channel::Human, &owner, human_doc), Ok(()));
        prop_assert_eq!(resolver.submit_doc(Channel::Function, &owner, fn_doc), Ok(()));

        // Checkpoint JSON round-trip must produce the exact same resolved IntentTick.
        let cp_json = serde_json::to_vec(&resolver.checkpoint())
            .map_err(|err| TestCaseError::fail(format!("serialize checkpoint: {err}")))?;
        let cp = serde_json::from_slice(&cp_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize checkpoint: {err}")))?;
        let mut restored = IntentResolver::from_checkpoint(cp)
            .map_err(|err| TestCaseError::fail(format!("from_checkpoint: {err}")))?;

        let tick_a = resolver.close();
        let tick_b = restored.close();
        prop_assert_eq!(&tick_a, &tick_b);
        prop_assert_eq!(tick_a.tick_id, open_tick);
        prop_assert_eq!(resolver.open_tick(), open_tick + 1);
        prop_assert_eq!(tick_a.effective.len(), 1);

        let eff = &tick_a.effective[0];
        match blending {
            Blending::HumanWins => {
                prop_assert_eq!(eff.source, IntentSource::Human);
                prop_assert_eq!(eff.action.as_ref(), Some(&human_action));
                prop_assert_eq!(
                    eff.superseded.as_ref().map(|s| s.source),
                    Some(Superseded::SupersededByHuman)
                );
            }
            Blending::DelegateWins => {
                prop_assert_eq!(eff.source, IntentSource::Function);
                prop_assert_eq!(eff.action.as_ref(), Some(&fn_action));
                prop_assert_eq!(
                    eff.superseded.as_ref().map(|s| s.source),
                    Some(Superseded::SupersededByDelegate)
                );
            }
        }

        // Next tick with no submissions must follow on_missing policy.
        let next_tick = resolver.close();
        let next_eff = &next_tick.effective[0];
        match on_missing {
            OnMissing::Repeat => {
                prop_assert_eq!(next_eff.source, IntentSource::FallbackRepeat);
                prop_assert_eq!(&next_eff.action, &eff.action);
            }
            OnMissing::Hold => {
                prop_assert_eq!(next_eff.source, IntentSource::FallbackHold);
                prop_assert!(next_eff.action.is_none());
            }
        }

        // Verify world_line strict ASCII-space boundary invariants.
        prop_assert_eq!(parse_line(""), None);
        prop_assert_eq!(parse_line(&entity), Some(WorldLine::Chat(entity)));
        prop_assert_eq!(
            parse_line(&format!("/logs {log_secs}")),
            Some(WorldLine::Logs {
                seconds: Some(log_secs)
            })
        );
        prop_assert!(matches!(
            parse_line(&format!("/logs\t{log_secs}")),
            Some(WorldLine::Message(_))
        ), "assertion failed");
    }

    #[test]
    fn prop_pure_call_memo_eligibility_scope_and_lru_budget(
        artifact in proptest::collection::vec(any::<u8>(), 1..32),
        input_bytes in proptest::collection::vec(any::<u8>(), 1..32),
        out_a in proptest::collection::vec(any::<u8>(), 1..32),
        snap_a in proptest::collection::vec(any::<u8>(), 1..32),
        out_b in proptest::collection::vec(any::<u8>(), 1..32),
        snap_b in proptest::collection::vec(any::<u8>(), 1..32),
        author_a in arb_id(),
        author_b in arb_id(),
        use_server_scope in any::<bool>(),
    ) {
        prop_assume!(author_a != author_b);

        let key_a = MemoKeyInput {
            artifact_hash: content_hash(&artifact),
            interface_hash: content_hash(b"iface-v1"),
            prior_snapshot_hash: content_hash(b"snap-0"),
            input_hash: content_hash(&input_bytes),
            engine_config: "cranelift-v1".to_owned(),
            hardware_class: "x86_64".to_owned(),
        };
        let key_b = MemoKeyInput {
            input_hash: content_hash(&[input_bytes.as_slice(), b"x"].concat()),
            ..key_a.clone()
        };
        prop_assert_eq!(memo_key(&key_a), memo_key(&key_a));
        prop_assert_ne!(memo_key(&key_a), memo_key(&key_b));

        // Length-prefix collision resistance across adjacent fields.
        let split_1 = MemoKeyInput {
            engine_config: "ab".to_owned(),
            hardware_class: "c".to_owned(),
            ..key_a.clone()
        };
        let split_2 = MemoKeyInput {
            engine_config: "a".to_owned(),
            hardware_class: "bc".to_owned(),
            ..key_a.clone()
        };
        prop_assert_ne!(memo_key(&split_1), memo_key(&split_2));

        let val_a = MemoValue {
            output: out_a,
            next_snapshot: snap_a,
        };
        let val_b = MemoValue {
            output: out_b,
            next_snapshot: snap_b,
        };
        let budget_usize = (val_a.output.len() + val_a.next_snapshot.len())
            .max(val_b.output.len() + val_b.next_snapshot.len());
        let budget = u64::try_from(budget_usize)
            .map_err(|err| TestCaseError::fail(format!("budget cast: {err}")))?;

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let memo = PureCallMemo::open(dir.path().to_path_buf(), budget)
            .map_err(|err| TestCaseError::fail(format!("open memo failed: {err}")))?;

        let eligible = MemoEligibility::new(true, std::iter::empty());
        let ineligible_grant = MemoEligibility::new(true, vec!["clock.now".to_owned()]);
        let ineligible_impure = MemoEligibility::new(false, std::iter::empty());
        prop_assert!(eligible.is_eligible());
        prop_assert!(!ineligible_grant.is_eligible());
        prop_assert!(!ineligible_impure.is_eligible());

        // Ineligible stores must be refused.
        let scope = if use_server_scope {
            CacheScope::Server
        } else {
            CacheScope::Author
        };
        let refused = memo
            .store(&key_a, &author_a, scope, &ineligible_grant, &val_a)
            .map_err(|err| TestCaseError::fail(format!("store ineligible: {err}")))?;
        prop_assert_eq!(refused, MemoStoreOutcome::Ineligible);
        prop_assert_eq!(memo.entry_count(), 0);

        // Eligible store succeeds and respects scope visibility.
        let stored_a = memo
            .store(&key_a, &author_a, scope, &eligible, &val_a)
            .map_err(|err| TestCaseError::fail(format!("store a: {err}")))?;
        prop_assert_eq!(stored_a, MemoStoreOutcome::Stored);
        prop_assert!(memo.total_bytes() <= budget);

        let hit_a = memo
            .lookup(&key_a, &author_a, &eligible)
            .map_err(|err| TestCaseError::fail(format!("lookup a: {err}")))?;
        prop_assert!(matches!(hit_a, MemoLookup::Hit { ref value, .. } if value == &val_a), "assertion failed");

        let lookup_b = memo
            .lookup(&key_a, &author_b, &eligible)
            .map_err(|err| TestCaseError::fail(format!("lookup b: {err}")))?;
        if use_server_scope {
            prop_assert!(matches!(lookup_b, MemoLookup::Hit { ref value, .. } if value == &val_a), "assertion failed");
        } else {
            prop_assert_eq!(lookup_b, MemoLookup::Miss);
        }

        // Storing a second value enforces LRU budget invariant.
        let stored_b = memo
            .store(&key_b, &author_a, scope, &eligible, &val_b)
            .map_err(|err| TestCaseError::fail(format!("store b: {err}")))?;
        prop_assert_eq!(stored_b, MemoStoreOutcome::Stored);
        prop_assert!(memo.total_bytes() <= budget);

        // Oversize value is refused without exceeding budget.
        let oversize = MemoValue {
            output: vec![0xAA; budget_usize + 1],
            next_snapshot: Vec::new(),
        };
        let over_outcome = memo
            .store(&key_b, &author_a, scope, &eligible, &oversize)
            .map_err(|err| TestCaseError::fail(format!("store oversize: {err}")))?;
        prop_assert_eq!(over_outcome, MemoStoreOutcome::Oversize);
        prop_assert!(memo.total_bytes() <= budget);
    }

    #[test]
    fn prop_rich_replica_convergence_prefetch_and_asset_immutability(
        room in arb_id(),
        other_room in arb_id(),
        target_hz in 30_u16..=60_u16,
        snap_payload in proptest::collection::vec(any::<u8>(), 1..32),
        delta_payload in proptest::collection::vec(any::<u8>(), 1..32),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        priority_a in 1_u8..=5_u8,
        priority_b in 6_u8..=10_u8,
    ) {
        prop_assume!(room != other_room);
        prop_assume!(digest_a != digest_b);

        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz: 20,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 2,
        };
        let mut tracker_a = RichReplicaTracker::new(room.clone(), cadence)
            .map_err(|err| TestCaseError::fail(format!("tracker_a new: {err}")))?;
        let mut tracker_b = RichReplicaTracker::new(room.clone(), cadence)
            .map_err(|err| TestCaseError::fail(format!("tracker_b new: {err}")))?;

        // Delta before baseline snapshot is rejected.
        let pre_delta = RichReplicaEnvelope::new(
            room.clone(),
            1,
            0,
            1,
            false,
            SyncState::Live,
            cadence,
            1,
            delta_payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("pre_delta new: {err}")))?;
        prop_assert_eq!(
            tracker_a.apply_replica(pre_delta),
            Err(WorldProfileError::NoSnapshot)
        );

        // Room mismatch is rejected.
        let wrong_room_snap = RichReplicaEnvelope::new(
            other_room,
            1,
            0,
            1,
            true,
            SyncState::Live,
            cadence,
            1,
            snap_payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("wrong_room_snap: {err}")))?;
        prop_assert!(matches!(
            tracker_a.apply_replica(wrong_room_snap),
            Err(WorldProfileError::RoomMismatch { .. })
        ), "assertion failed");

        // Identical snapshot + contiguous delta converge to identical state_blake3.
        let snap = RichReplicaEnvelope::new(
            room.clone(),
            1,
            0,
            10,
            true,
            SyncState::Live,
            cadence,
            4,
            snap_payload,
        )
        .map_err(|err| TestCaseError::fail(format!("snap new: {err}")))?;
        tracker_a
            .apply_replica(snap.clone())
            .map_err(|err| TestCaseError::fail(format!("apply snap a: {err}")))?;
        tracker_b
            .apply_replica(snap)
            .map_err(|err| TestCaseError::fail(format!("apply snap b: {err}")))?;

        let delta = RichReplicaEnvelope::new(
            room,
            1,
            10,
            11,
            false,
            SyncState::Live,
            cadence,
            5,
            delta_payload,
        )
        .map_err(|err| TestCaseError::fail(format!("delta new: {err}")))?;
        tracker_a
            .apply_replica(delta.clone())
            .map_err(|err| TestCaseError::fail(format!("apply delta a: {err}")))?;
        tracker_b
            .apply_replica(delta)
            .map_err(|err| TestCaseError::fail(format!("apply delta b: {err}")))?;

        prop_assert_eq!(tracker_a.state_blake3(), tracker_b.state_blake3());
        prop_assert_eq!(tracker_a.epoch(), 1);
        prop_assert_eq!(tracker_a.head_seq(), 11);

        // Prefetch queues stay bounded by MAX_PREFETCH_ROOMS / MAX_PREFETCH_CABINETS.
        let rooms: Vec<String> = (0..MAX_PREFETCH_ROOMS)
            .map(|idx| format!("room-{idx}"))
            .collect();
        let cabinets: Vec<String> = (0..MAX_PREFETCH_CABINETS)
            .map(|idx| format!("cab-{idx}"))
            .collect();
        tracker_a
            .enqueue_prefetch(PrefetchHint {
                room_ids: rooms,
                cabinet_ids: cabinets,
                priority: priority_a,
            })
            .map_err(|err| TestCaseError::fail(format!("prefetch low: {err}")))?;
        tracker_a
            .enqueue_prefetch(PrefetchHint {
                room_ids: vec!["vip-room".to_owned()],
                cabinet_ids: vec!["vip-cab".to_owned()],
                priority: priority_b,
            })
            .map_err(|err| TestCaseError::fail(format!("prefetch high: {err}")))?;
        prop_assert!(tracker_a.prefetch_rooms().len() <= MAX_PREFETCH_ROOMS);
        prop_assert!(tracker_a.prefetch_cabinets().len() <= MAX_PREFETCH_CABINETS);
        prop_assert!(tracker_a.prefetch_rooms().iter().any(|e| e.id == "vip-room"));

        // Immutable asset digest mutation or downgrade must fail closed.
        let asset = AssetDescriptor {
            asset_id: "hero-mesh".to_owned(),
            blake3_digest: digest_a,
            url: "https://cdn.example.invalid/hero.glb".to_owned(),
            byte_len: 1024,
            content_type: "model/gltf-binary".to_owned(),
            immutable: true,
        };
        tracker_a
            .register_asset(asset.clone())
            .map_err(|err| TestCaseError::fail(format!("register asset: {err}")))?;
        let mut mutated = asset;
        mutated.blake3_digest = digest_b;
        prop_assert!(matches!(
            tracker_a.register_asset(mutated),
            Err(WorldProfileError::ImmutableAssetConflict(_))
        ));
    }
}
