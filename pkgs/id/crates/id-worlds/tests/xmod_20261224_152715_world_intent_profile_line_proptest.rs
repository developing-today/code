//! Cross-module property-based tests for `world_intent`, `world_profile`, and `world_line`.
//!
//! Additive audit coverage for `developing-today/code` (`pkgs/id/crates/id-worlds`, Refs #20785).

#![allow(missing_docs)]

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::{AssetDescriptor, InterpolationCadence, RichReplicaEnvelope};
use id_worlds::world_intent::{
    Blending, Channel, EntityConfig, INTENT_VERSION, IntentDoc, IntentRefusal, IntentResolver,
    IntentSource, OnMissing,
};
use id_worlds::world_line::{WorldLine, parse_line};
use id_worlds::world_profile::{RichReplicaTracker, WorldProfileError};
use proptest::prelude::*;

fn valid_cadence(target_hz: u16) -> InterpolationCadence {
    InterpolationCadence {
        target_hz,
        tick_rate_hz: 60,
        max_extrapolation_ms: 100,
        jitter_buffer_frames: 2,
    }
}

fn make_asset(id: String, digest: [u8; 32], immutable: bool) -> AssetDescriptor {
    AssetDescriptor {
        url: format!("https://cdn.example.com/assets/{id}"),
        asset_id: id,
        blake3_digest: digest,
        byte_len: 512,
        content_type: "application/octet-stream".to_owned(),
        immutable,
    }
}

proptest! {
    #[test]
    fn intent_resolver_blending_fallbacks_and_checkpoint_roundtrip(
        start_tick in 1_u64..=10_000_u64,
        human_val in -1_000_i64..=1_000_i64,
        fn_val in -1_000_i64..=1_000_i64,
        delegate_wins in any::<bool>(),
        hold_on_missing in any::<bool>(),
    ) {
        let mut resolver = IntentResolver::new(start_tick);
        let blending = if delegate_wins {
            Blending::DelegateWins
        } else {
            Blending::HumanWins
        };
        let on_missing = if hold_on_missing {
            OnMissing::Hold
        } else {
            OnMissing::Repeat
        };
        resolver.configure(
            "ship-1",
            EntityConfig {
                owner: "alice".to_owned(),
                blending,
                on_missing,
            },
        );

        // Wrong owner, late tick, future tick, wrong version, and mismatched expires_tick are refused.
        let wrong_owner = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: start_tick,
            entity: "ship-1".to_owned(),
            action: serde_json::json!(human_val),
            expires_tick: start_tick,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "bob", wrong_owner),
            Err(IntentRefusal::EntityNotOwned)
        );

        let late_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: start_tick - 1,
            entity: "ship-1".to_owned(),
            action: serde_json::json!(human_val),
            expires_tick: start_tick - 1,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "alice", late_doc),
            Err(IntentRefusal::Late)
        );

        let future_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: start_tick + 1,
            entity: "ship-1".to_owned(),
            action: serde_json::json!(human_val),
            expires_tick: start_tick + 1,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "alice", future_doc),
            Err(IntentRefusal::Malformed)
        );

        let bad_expiry = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: start_tick,
            entity: "ship-1".to_owned(),
            action: serde_json::json!(human_val),
            expires_tick: start_tick + 1,
        };
        prop_assert_eq!(
            resolver.submit_doc(Channel::Human, "alice", bad_expiry),
            Err(IntentRefusal::Malformed)
        );

        // Submit both channels on the open tick.
        let h_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: start_tick,
            entity: "ship-1".to_owned(),
            action: serde_json::json!(human_val),
            expires_tick: start_tick,
        };
        let f_doc = IntentDoc {
            intent_version: INTENT_VERSION,
            tick: start_tick,
            entity: "ship-1".to_owned(),
            action: serde_json::json!(fn_val),
            expires_tick: start_tick,
        };
        prop_assert!(resolver.submit_doc(Channel::Human, "alice", h_doc).is_ok());
        prop_assert!(resolver.submit_doc(Channel::Function, "alice", f_doc).is_ok());

        // Checkpoint round-trip must produce an identical resolved tick.
        let cp = resolver.checkpoint();
        let restored = IntentResolver::from_checkpoint(cp);
        let Ok(mut restored) = restored else {
            return Err(TestCaseError::fail("checkpoint must restore cleanly"));
        };

        let tick_a = resolver.close();
        let tick_b = restored.close();
        prop_assert_eq!(&tick_a, &tick_b);
        prop_assert_eq!(tick_a.tick_id, start_tick);
        prop_assert_eq!(tick_a.effective.len(), 1);
        let eff = &tick_a.effective[0];
        if delegate_wins {
            prop_assert_eq!(eff.source, IntentSource::Function);
            prop_assert_eq!(eff.action.as_ref(), Some(&serde_json::json!(fn_val)));
        } else {
            prop_assert_eq!(eff.source, IntentSource::Human);
            prop_assert_eq!(eff.action.as_ref(), Some(&serde_json::json!(human_val)));
        }
        prop_assert!(eff.superseded.is_some());

        // Next tick with empty slots tests OnMissing fallback.
        let next_tick = resolver.close();
        prop_assert_eq!(next_tick.tick_id, start_tick + 1);
        let next_eff = &next_tick.effective[0];
        if hold_on_missing {
            prop_assert_eq!(next_eff.source, IntentSource::FallbackHold);
            prop_assert!(next_eff.action.is_none());
        } else {
            prop_assert_eq!(next_eff.source, IntentSource::FallbackRepeat);
            prop_assert_eq!(next_eff.action.as_ref(), eff.action.as_ref());
        }
    }

    #[test]
    fn rich_replica_tracker_epoch_seq_and_immutable_asset_invariants(
        epoch in 2_u64..=50_u64,
        snap_seq in 1_u64..=50_u64,
        step in 1_u64..=10_u64,
        hz in 30_u16..=60_u16,
        snap_payload in prop::collection::vec(any::<u8>(), 1..=24),
        delta_payload in prop::collection::vec(any::<u8>(), 1..=24),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
    ) {
        let cadence = valid_cadence(hz);
        let Ok(mut tracker) = RichReplicaTracker::new("room-alpha".to_owned(), cadence) else {
            return Err(TestCaseError::fail("valid room and cadence must construct"));
        };

        // Delta before initial snapshot is rejected.
        let Ok(early_delta) = RichReplicaEnvelope::new(
            "room-alpha".to_owned(),
            epoch,
            0,
            1,
            false,
            SyncState::Live,
            cadence,
            1,
            delta_payload.clone(),
        ) else {
            return Err(TestCaseError::fail("valid envelope expected"));
        };
        prop_assert_eq!(
            tracker.apply_replica(early_delta),
            Err(WorldProfileError::NoSnapshot)
        );

        // Wrong room is rejected.
        let Ok(wrong_room) = RichReplicaEnvelope::new(
            "room-beta".to_owned(),
            epoch,
            0,
            snap_seq,
            true,
            SyncState::Live,
            cadence,
            2,
            snap_payload.clone(),
        ) else {
            return Err(TestCaseError::fail("valid envelope expected"));
        };
        prop_assert!(matches!(
            tracker.apply_replica(wrong_room),
            Err(WorldProfileError::RoomMismatch { .. })
        ), "expected Err(WorldProfileError::RoomMismatch)");

        // Baseline snapshot succeeds.
        let Ok(snap) = RichReplicaEnvelope::new(
            "room-alpha".to_owned(),
            epoch,
            0,
            snap_seq,
            true,
            SyncState::Live,
            cadence,
            2,
            snap_payload.clone(),
        ) else {
            return Err(TestCaseError::fail("valid snapshot expected"));
        };
        prop_assert!(tracker.apply_replica(snap).is_ok());
        prop_assert!(tracker.has_snapshot());
        prop_assert_eq!(tracker.epoch(), epoch);
        prop_assert_eq!(tracker.head_seq(), snap_seq);

        // Epoch regression and delta epoch jump are rejected.
        let Ok(reg_snap) = RichReplicaEnvelope::new(
            "room-alpha".to_owned(),
            epoch - 1,
            0,
            snap_seq,
            true,
            SyncState::Live,
            cadence,
            2,
            snap_payload,
        ) else {
            return Err(TestCaseError::fail("valid envelope expected"));
        };
        prop_assert!(matches!(
            tracker.apply_replica(reg_snap),
            Err(WorldProfileError::EpochRegression { .. })
        ), "expected Err(WorldProfileError::EpochRegression)");

        let Ok(jump_delta) = RichReplicaEnvelope::new(
            "room-alpha".to_owned(),
            epoch + 1,
            snap_seq,
            snap_seq + step,
            false,
            SyncState::Live,
            cadence,
            2,
            delta_payload.clone(),
        ) else {
            return Err(TestCaseError::fail("valid envelope expected"));
        };
        prop_assert!(matches!(
            tracker.apply_replica(jump_delta),
            Err(WorldProfileError::EpochJump { .. })
        ), "expected Err(WorldProfileError::EpochJump)");

        // Contiguous delta advances head_seq and updates rolling blake3.
        let Ok(delta) = RichReplicaEnvelope::new(
            "room-alpha".to_owned(),
            epoch,
            snap_seq,
            snap_seq + step,
            false,
            SyncState::Live,
            cadence,
            3,
            delta_payload,
        ) else {
            return Err(TestCaseError::fail("valid delta expected"));
        };
        let before_hash = tracker.state_blake3();
        prop_assert!(tracker.apply_replica(delta).is_ok());
        prop_assert_eq!(tracker.head_seq(), snap_seq + step);
        prop_assert_ne!(tracker.state_blake3(), before_hash);

        // Immutable asset protection: cannot downgrade immutability or mutate digest.
        let asset_imm = make_asset("mesh-1".to_owned(), digest_a, true);
        prop_assert!(tracker.register_asset(asset_imm).is_ok());
        let downgrade = make_asset("mesh-1".to_owned(), digest_a, false);
        prop_assert!(matches!(
            tracker.register_asset(downgrade),
            Err(WorldProfileError::ImmutableAssetConflict(_))
        ), "expected Err(WorldProfileError::ImmutableAssetConflict)");
        if digest_a != digest_b {
            let mutate = make_asset("mesh-1".to_owned(), digest_b, true);
            prop_assert!(matches!(
                tracker.register_asset(mutate),
                Err(WorldProfileError::ImmutableAssetConflict(_))
            ), "expected Err(WorldProfileError::ImmutableAssetConflict)");
        }
    }

    #[test]
    fn world_line_parse_verb_boundaries_and_utf8_safety(
        chat_body in "[a-zA-Z0-9 _.-]{1,40}",
        proposal in 0_u64..=10_000_u64,
        seconds in 1_u64..=86_400_u64,
        arbitrary in ".*",
    ) {
        prop_assert_eq!(parse_line(""), None);

        // Plain non-slash line parses as Chat.
        prop_assert_eq!(
            parse_line(&chat_body),
            Some(WorldLine::Chat(chat_body.clone()))
        );

        // Tab is never a valid verb boundary (#4492).
        prop_assert!(matches!(parse_line("/help\tme"), Some(WorldLine::Message(_))), "expected Some");
        prop_assert!(matches!(
            parse_line("/logs\t5"),
            Some(WorldLine::Message(_))
        ), "expected Some");

        // Exact zero-arg verbs.
        prop_assert_eq!(parse_line("/stats"), Some(WorldLine::Stats));
        prop_assert_eq!(parse_line("/caps"), Some(WorldLine::Caps));
        prop_assert_eq!(parse_line("/queue"), Some(WorldLine::Queue));
        prop_assert_eq!(parse_line("/flush"), Some(WorldLine::Flush));
        prop_assert_eq!(parse_line("/help"), Some(WorldLine::Help));
        prop_assert_eq!(parse_line("/quit"), Some(WorldLine::Quit));
        prop_assert_eq!(parse_line("/anchor list"), Some(WorldLine::AnchorList));

        // Parameterized verbs.
        prop_assert_eq!(
            parse_line(&format!("/logs {seconds}")),
            Some(WorldLine::Logs {
                seconds: Some(seconds)
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/anchor confirm {proposal}")),
            Some(WorldLine::AnchorConfirm { proposal })
        );

        // Arbitrary UTF-8 never panics.
        let _ = parse_line(&arbitrary);
    }
}
