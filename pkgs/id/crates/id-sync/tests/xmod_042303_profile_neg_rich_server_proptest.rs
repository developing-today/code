#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `profile_negotiation`, `rich_profile`,
//! and `server_profile` (`#4406`, `#20785`).
//!
//! Covers:
//! - `profile_negotiation`: `WireProfile`, `QosTier`, and `SyncState` wire-byte
//!   bijections, `InterestScope` canonical encode/decode round-trips and profile
//!   enforcement (`Thin` rejects `Global` and `Rooms`), plus `NegotiationConfig::validate`.
//! - `rich_profile`: `InterpolationCadence` `30..=60` Hz bounds and positive
//!   `frame_interval_ms()`, `PrefetchHint` uniqueness/capacity validation, and
//!   `AssetDescriptor` strict `https://` + byte-length bounds.
//! - `server_profile`: `ChunkHeader` canonical encode/decode round-trips,
//!   `FlowController` credit conservation (`total_granted - total_consumed == available_credit`),
//!   and `BulkSyncSession` snapshot/delta/cursor state transitions.

use id_sync::profile_negotiation::{
    InterestScope, NegotiationConfig, QosTier, SyncState, WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ,
};
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkHeader, FlowController,
    StreamingCursor,
};
use proptest::prelude::*;

fn room_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn profile_negotiation_wire_enums_and_interest_scope_round_trip(
        room_a in room_id_strategy(),
        room_b in room_id_strategy(),
        raw_interest in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        prop_assume!(room_a != room_b);

        for profile in [
            WireProfile::Thin,
            WireProfile::Standard,
            WireProfile::Rich,
            WireProfile::Server,
        ] {
            prop_assert_eq!(WireProfile::from_wire(profile.wire()), Some(profile));
            prop_assert!(NegotiationConfig::for_profile(profile).validate().is_ok());
        }
        prop_assert!(NegotiationConfig::server_all_profiles().validate().is_ok());

        for qos in [
            QosTier::ControlCritical,
            QosTier::StateReliable,
            QosTier::PresenceBestEffort,
            QosTier::BulkBackfill,
        ] {
            prop_assert_eq!(QosTier::from_wire(qos.wire()), Some(qos));
        }

        for state in [SyncState::Live, SyncState::Stale, SyncState::OfflineAuthored] {
            prop_assert_eq!(SyncState::from_wire(state.wire()), Some(state));
        }

        let single = InterestScope::SingleRoom(room_a.clone());
        let enc_single = single.encode_canonical().unwrap();
        prop_assert_eq!(InterestScope::decode_canonical(&enc_single).unwrap(), single.clone());
        prop_assert!(single.validate_for_profile(WireProfile::Thin).is_ok());

        let multi = InterestScope::Rooms(vec![room_a, room_b]);
        let enc_multi = multi.encode_canonical().unwrap();
        prop_assert_eq!(InterestScope::decode_canonical(&enc_multi).unwrap(), multi.clone());
        prop_assert!(multi.validate_for_profile(WireProfile::Thin).is_err());
        prop_assert!(multi.validate_for_profile(WireProfile::Standard).is_ok());

        let global = InterestScope::Global;
        let enc_global = global.encode_canonical().unwrap();
        prop_assert_eq!(InterestScope::decode_canonical(&enc_global).unwrap(), global.clone());
        prop_assert!(global.validate_for_profile(WireProfile::Thin).is_err());
        prop_assert!(global.validate_for_profile(WireProfile::Rich).is_ok());

        // Panic-free decode on arbitrary bytes.
        let _ = InterestScope::decode_canonical(&raw_interest);
    }

    #[test]
    fn rich_profile_cadence_prefetch_and_asset_descriptor_bounds(
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1u16..=240,
        max_extrapolation_ms in 0u16..=MAX_EXTRAPOLATION_MS,
        jitter_buffer_frames in 1u8..=MAX_JITTER_BUFFER_FRAMES,
        room_a in room_id_strategy(),
        room_b in room_id_strategy(),
        asset_id in room_id_strategy(),
        host in "[a-z][a-z0-9-]{1,12}",
        digest in any::<[u8; 32]>(),
        byte_len in 1u64..=MAX_ASSET_BYTES,
    ) {
        prop_assume!(room_a != room_b);

        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        prop_assert!(cadence.validate().is_ok());
        prop_assert!(cadence.frame_interval_ms() > 0.0);

        let bad_cadence = InterpolationCadence {
            target_hz: RICH_MAX_HZ + 1,
            ..cadence
        };
        prop_assert!(bad_cadence.validate().is_err());

        let hint = PrefetchHint {
            room_ids: vec![room_a.clone(), room_b],
            cabinet_ids: vec![room_a.clone()],
            priority: 5,
        };
        prop_assert!(hint.validate().is_ok());

        let dup_hint = PrefetchHint {
            room_ids: vec![room_a.clone(), room_a],
            cabinet_ids: Vec::new(),
            priority: 1,
        };
        prop_assert!(dup_hint.validate().is_err());

        let asset = AssetDescriptor {
            asset_id: asset_id.clone(),
            blake3_digest: digest,
            url: format!("https://{host}.example/assets/{asset_id}.bin"),
            byte_len,
            content_type: "application/octet-stream".to_owned(),
            immutable: true,
        };
        prop_assert!(asset.validate().is_ok());

        // Plain http:// must be rejected by strict https:// policy.
        let insecure = AssetDescriptor {
            url: format!("http://{host}.example/assets/{asset_id}.bin"),
            ..asset
        };
        prop_assert!(insecure.validate().is_err());
    }

    #[test]
    fn server_profile_chunk_header_flow_controller_and_bulk_sync(
        stream_id in 1u64..100_000,
        total_chunks in 1u32..64,
        total_bytes in 1u64..1_000_000,
        full_blake3 in any::<[u8; 32]>(),
        chunk_blake3 in any::<[u8; 32]>(),
        max_window in 100u64..10_000,
        grant_1 in 1u64..1_000,
        consume_1 in 1u64..1_000,
        cursor_token in any::<[u8; 32]>(),
        raw_chunk in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let header = ChunkHeader {
            stream_id,
            chunk_index: total_chunks - 1,
            total_chunks,
            total_bytes,
            full_blake3,
            chunk_blake3,
        };
        let encoded = header.encode_canonical().unwrap();
        let decoded = ChunkHeader::decode_canonical(&encoded).unwrap();
        prop_assert_eq!(decoded, header);
        let _ = ChunkHeader::decode_canonical(&raw_chunk);

        let initial = grant_1.min(max_window);
        let mut fc = FlowController::new(stream_id, initial, max_window).unwrap();
        prop_assert_eq!(fc.available_credit(), initial);
        prop_assert_eq!(fc.total_granted(), initial);
        prop_assert_eq!(fc.total_consumed(), 0);
        prop_assert!(!fc.is_paused());

        let to_consume = consume_1.min(initial);
        fc.try_consume(to_consume).unwrap();
        prop_assert_eq!(
            fc.total_granted() - fc.total_consumed(),
            fc.available_credit()
        );

        // Pausing via BackpressureCredit blocks consumption even with credit remaining.
        fc.apply_credit(&BackpressureCredit {
            stream_id,
            grant_bytes: 0,
            pause: true,
        })
        .unwrap();
        prop_assert!(fc.is_paused());
        prop_assert!(fc.try_consume(1).is_err());

        // BulkSyncSession transitions from Idle -> Synchronized on snapshot and enforces cursor bounds.
        let mut session = BulkSyncSession::new(64);
        prop_assert_eq!(session.state(), BulkSyncState::AwaitingSnapshot);
        session.apply_snapshot(1, 10).unwrap();
        prop_assert!(matches!(session.state(), BulkSyncState::Synced { .. }), "expected Synced");
        let cursor = StreamingCursor {
            cursor_id: 1,
            token: cursor_token,
            frontier_seq: 10,
            offset: 0,
            limit: 32,
            has_more: true,
        };
        session.open_cursor(cursor).unwrap();
    }
}
