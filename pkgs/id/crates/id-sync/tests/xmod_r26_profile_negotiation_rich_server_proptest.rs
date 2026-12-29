//! Cross-module property-based tests for `profile_negotiation`, `rich_profile`,
//! and `server_profile` (Run 26).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    InterestScope, NegotiationConfig, QosTier, SyncState, WireProfile,
};
use id_sync::rich_profile::{
    InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES, RICH_MAX_HZ, RICH_MIN_HZ,
};
use id_sync::server_profile::{
    BackpressureCredit, ChunkHeader, FlowController, ServerProfileError,
};
use proptest::prelude::*;

fn arb_wire_profile() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Standard),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
    ]
}

fn arb_qos_tier() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
        Just(QosTier::BulkBackfill),
    ]
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `WireProfile`, `QosTier`, and `SyncState` wire encodings are bijective,
    /// `NegotiationConfig::for_profile` always validates, and profile frame
    /// budgets are strictly increasing from `Thin` to `Server`.
    #[test]
    fn wire_profile_qos_sync_state_bijections_and_configs(
        profile in arb_wire_profile(),
        qos in arb_qos_tier(),
        sync_state in arb_sync_state(),
        room in "[a-z0-9_-]{1,24}",
    ) {
        prop_assert_eq!(WireProfile::from_wire(profile.wire()), Some(profile));
        prop_assert_eq!(QosTier::from_wire(qos.wire()), Some(qos));
        prop_assert_eq!(SyncState::from_wire(sync_state.wire()), Some(sync_state));

        let cfg = NegotiationConfig::for_profile(profile);
        prop_assert!(cfg.validate().is_ok());

        prop_assert!(WireProfile::Thin.limits().max_frame_bytes < WireProfile::Standard.limits().max_frame_bytes);
        prop_assert!(WireProfile::Standard.limits().max_frame_bytes < WireProfile::Rich.limits().max_frame_bytes);
        prop_assert!(WireProfile::Rich.limits().max_frame_bytes < WireProfile::Server.limits().max_frame_bytes);

        let scope = InterestScope::SingleRoom(room);
        prop_assert!(scope.validate_for_profile(profile).is_ok());
        let encoded = scope.encode_canonical().unwrap();
        let decoded = InterestScope::decode_canonical(&encoded).unwrap();
        prop_assert_eq!(decoded, scope);
    }

    /// `InterpolationCadence::validate` accepts exactly the contract ranges
    /// (`30..=60 Hz`, `tick_rate_hz > 0`, `max_extrapolation_ms <= 500`,
    /// `jitter_buffer_frames in 1..=16`) and computes finite positive intervals.
    #[test]
    fn interpolation_cadence_boundary_validation(
        target_hz in 0_u16..120_u16,
        tick_rate_hz in 0_u16..120_u16,
        max_extrapolation_ms in 0_u16..1000_u16,
        jitter_buffer_frames in 0_u8..32_u8,
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        let expected_ok = (RICH_MIN_HZ..=RICH_MAX_HZ).contains(&target_hz)
            && tick_rate_hz > 0
            && max_extrapolation_ms <= MAX_EXTRAPOLATION_MS
            && (1..=MAX_JITTER_BUFFER_FRAMES).contains(&jitter_buffer_frames);

        prop_assert_eq!(cadence.validate().is_ok(), expected_ok);
        if expected_ok {
            let ms = cadence.frame_interval_ms();
            prop_assert!(ms.is_finite() && ms > 0.0);
        }
    }

    /// `FlowController` preserves credit conservation (`total_granted - total_consumed == available_credit`),
    /// enforces pause/window-exhaustion refusals, and `ChunkHeader` round-trips canonically.
    #[test]
    fn server_flow_controller_conservation_and_chunk_header_round_trip(
        stream_id in 1_u64..10_000_u64,
        max_window in 100_u64..100_000_u64,
        init_frac in 0_u64..=100_u64,
        consume_a in 0_u64..50_000_u64,
        total_chunks in 1_u32..16_u32,
        chunk_index in 0_u32..16_u32,
        total_bytes in 1_u64..1_000_000_u64,
        digest in any::<[u8; 32]>(),
    ) {
        let initial = (max_window * init_frac) / 100;
        let mut fc = FlowController::new(stream_id, initial, max_window).unwrap();
        prop_assert_eq!(fc.available_credit(), initial);
        prop_assert_eq!(fc.total_granted(), initial);
        prop_assert_eq!(fc.total_consumed(), 0);
        prop_assert!(!fc.is_paused());

        if consume_a <= initial {
            fc.try_consume(consume_a).unwrap();
            prop_assert_eq!(fc.total_granted() - fc.total_consumed(), fc.available_credit());
        } else {
            prop_assert!(matches!(
                fc.try_consume(consume_a),
                Err(ServerProfileError::WindowExhausted { .. })
            ), "expected WindowExhausted");
        }

        // Pausing blocks any subsequent consumption even when credit remains.
        fc.apply_credit(&BackpressureCredit {
            stream_id,
            grant_bytes: 0,
            pause: true,
        })
        .unwrap();
        prop_assert!(fc.is_paused());
        prop_assert!(matches!(
            fc.try_consume(0),
            Err(ServerProfileError::Paused { .. })
        ), "expected Paused");

        // ChunkHeader canonical round-trip.
        let hdr = ChunkHeader {
            stream_id,
            chunk_index: chunk_index % total_chunks,
            total_chunks,
            total_bytes,
            full_blake3: digest,
            chunk_blake3: digest,
        };
        let bytes = hdr.encode_canonical().unwrap();
        let rt = ChunkHeader::decode_canonical(&bytes).unwrap();
        prop_assert_eq!(rt, hdr);
    }
}
