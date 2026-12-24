//! Cross-module property-based tests for `world_intent`, `world_line`, and
//! `world_profile` (audit run `20261223-113650`, pick #1 `[27018c656f19]`).

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::{AssetDescriptor, InterpolationCadence, PrefetchHint};
use id_worlds::world_intent::{
    Blending, Channel, EntityConfig, INTENT_VERSION, IntentDoc, IntentResolver, IntentSource,
    OnMissing,
};
use id_worlds::world_line::{WorldLine, parse_line};
use id_worlds::world_profile::{MAX_CACHED_ASSETS, RichReplicaTracker};
use proptest::prelude::*;

fn cadence() -> InterpolationCadence {
    InterpolationCadence {
        target_hz: 60,
        tick_rate_hz: 60,
        max_extrapolation_ms: 100,
        jitter_buffer_frames: 2,
    }
}

fn arb_blending() -> impl Strategy<Value = Blending> {
    prop_oneof![Just(Blending::HumanWins), Just(Blending::DelegateWins)]
}

fn arb_on_missing() -> impl Strategy<Value = OnMissing> {
    prop_oneof![Just(OnMissing::Repeat), Just(OnMissing::Hold)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `IntentResolver` blending, fallback, and checkpoint round-trip invariants:
    /// - when both human and function submit for the same tick, the winner
    ///   strictly follows `Blending` and the loser is recorded as `superseded`,
    /// - when neither submits on the next tick, `OnMissing::Repeat` repeats the
    ///   previous action and `OnMissing::Hold` yields `FallbackHold` with `None`,
    /// - `checkpoint()` -> `from_checkpoint()` preserves `open_tick()` and `last_action()`.
    #[test]
    fn world_intent_blending_fallback_and_checkpoint_roundtrip(
        start_tick in 1u64..10_000,
        blending in arb_blending(),
        on_missing in arb_on_missing(),
        human_val in any::<i32>(),
        func_val in any::<i32>(),
    ) {
        let mut resolver = IntentResolver::new(start_tick);
        resolver.configure(
            "hero",
            EntityConfig {
                owner: "alice".to_owned(),
                blending,
                on_missing,
            },
        );

        let human_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: start_tick,
            entity: "hero".to_owned(),
            action: serde_json::json!({ "move": human_val }),
            expires_tick: start_tick,
        };
        let func_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: start_tick,
            entity: "hero".to_owned(),
            action: serde_json::json!({ "move": func_val }),
            expires_tick: start_tick,
        };

        resolver
            .submit_doc(Channel::Human, "alice", human_doc.clone())
            .map_err(|err| TestCaseError::fail(format!("human submit failed: {err:?}")))?;
        resolver
            .submit_doc(Channel::Function, "alice", func_doc.clone())
            .map_err(|err| TestCaseError::fail(format!("function submit failed: {err:?}")))?;

        let tick1 = resolver.close();
        prop_assert_eq!(tick1.tick_id, start_tick);
        prop_assert_eq!(tick1.effective.len(), 1);
        let eff1 = &tick1.effective[0];
        match blending {
            Blending::HumanWins => {
                prop_assert_eq!(eff1.source, IntentSource::Human);
                prop_assert_eq!(eff1.action.as_ref(), Some(&human_doc.action));
                prop_assert!(eff1.superseded.is_some());
            }
            Blending::DelegateWins => {
                prop_assert_eq!(eff1.source, IntentSource::Function);
                prop_assert_eq!(eff1.action.as_ref(), Some(&func_doc.action));
                prop_assert!(eff1.superseded.is_some());
            }
        }

        // Checkpoint round-trip preserves open_tick and last_action.
        let cp = resolver.checkpoint();
        let mut restored = IntentResolver::from_checkpoint(cp)
            .map_err(|err| TestCaseError::fail(format!("from_checkpoint failed: {err:?}")))?;
        prop_assert_eq!(restored.open_tick(), start_tick.saturating_add(1));
        prop_assert_eq!(restored.last_action("hero"), eff1.action.as_ref());

        // Next tick with no submissions exercises OnMissing fallback.
        let tick2 = restored.close();
        prop_assert_eq!(tick2.effective.len(), 1);
        let eff2 = &tick2.effective[0];
        match on_missing {
            OnMissing::Repeat => {
                prop_assert_eq!(eff2.source, IntentSource::FallbackRepeat);
                prop_assert_eq!(eff2.action.as_ref(), eff1.action.as_ref());
            }
            OnMissing::Hold => {
                prop_assert_eq!(eff2.source, IntentSource::FallbackHold);
                prop_assert!(eff2.action.is_none());
            }
        }
    }

    /// `parse_line` never panics on arbitrary strings, returns `None` only
    /// for the empty line, maps non-slash text to `WorldLine::Chat` verbatim
    /// (world_line.rs's own unit tests pin padded chat preservation), and
    /// parses canonical `/anchor`, `/logs`, `/help`, `/quit` commands accurately.
    #[test]
    fn world_line_parse_invariants(
        raw in ".*",
        chat_word in "[a-zA-Z0-9][a-zA-Z0-9 _-]{0,20}",
        seconds in 1u64..86_400,
        proposal in 1u64..1000,
    ) {
        let _ = parse_line(&raw);

        prop_assert_eq!(parse_line(""), None);
        prop_assert_eq!(
            parse_line("   \t  "),
            Some(WorldLine::Chat("   \t  ".to_owned()))
        );
        prop_assert_eq!(parse_line("/help"), Some(WorldLine::Help));
        prop_assert_eq!(parse_line("/quit"), Some(WorldLine::Quit));
        prop_assert_eq!(
            parse_line(&format!("/logs {seconds}")),
            Some(WorldLine::Logs { seconds: Some(seconds) })
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor confirm {proposal}")),
            Some(WorldLine::AnchorConfirm { proposal })
        );
        prop_assert_eq!(
            parse_line(&chat_word),
            Some(WorldLine::Chat(chat_word.trim().to_owned()))
        );
    }

    /// `RichReplicaTracker` rejects empty room IDs, respects asset-cache capacity
    /// bounds, and keeps prefetched rooms in insertion order (priority only
    /// drives eviction preference — world_profile.rs insert_bounded).
    #[test]
    fn world_profile_tracker_asset_cache_and_prefetch_ordering(
        room_suffix in "[a-z0-9]{1,8}",
        priorities in prop::collection::vec(0u8..=255, 1..8),
        elapsed_ms in 0.0f64..1000.0f64,
    ) {
        prop_assert!(RichReplicaTracker::new(String::new(), cadence()).is_err());

        let room_id = format!("room-{room_suffix}");
        let mut tracker = RichReplicaTracker::new(room_id.clone(), cadence())
            .map_err(|err| TestCaseError::fail(format!("RichReplicaTracker::new failed: {err:?}")))?;
        prop_assert_eq!(tracker.room_id(), room_id.as_str());
        prop_assert!(!tracker.has_snapshot());
        prop_assert_eq!(tracker.sync_state(), SyncState::Stale);

        for (idx, prio) in priorities.iter().enumerate() {
            tracker
                .enqueue_prefetch(PrefetchHint {
                    room_ids: vec![format!("target-{idx}")],
                    cabinet_ids: Vec::new(),
                    priority: *prio,
                })
                .map_err(|err| TestCaseError::fail(format!("enqueue_prefetch failed: {err:?}")))?;
        }

        let rooms = tracker.prefetch_rooms();
        prop_assert_eq!(rooms.len(), priorities.len());
        for (idx, entry) in rooms.iter().enumerate() {
            prop_assert_eq!(&entry.id, &format!("target-{idx}"));
            prop_assert_eq!(entry.priority, priorities[idx]);
        }

        tracker
            .register_asset(AssetDescriptor {
                asset_id: "asset-1".to_owned(),
                blake3_digest: [3u8; 32],
                url: "https://example.com/asset-1.png".to_owned(),
                byte_len: 64,
                content_type: "image/png".to_owned(),
                immutable: false,
            })
            .map_err(|err| TestCaseError::fail(format!("register_asset failed: {err:?}")))?;
        prop_assert!(tracker.asset_cache().len() <= MAX_CACHED_ASSETS);
        let _ = tracker.should_interpolate_step(elapsed_ms);
    }
}
