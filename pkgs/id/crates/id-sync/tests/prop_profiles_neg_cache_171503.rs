//! Property-based tests for `negative_cache`, `profile_negotiation`, `rich_profile`, and `server_profile`.
//!
//! Producer batch `20261224-171503` (Run 61, Rank #3).

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::profile_negotiation::{
    CAP_KNOWN_MASK, QosTier, SyncState, WireProfile, validate_room_id,
};
use id_sync::rich_profile::{
    InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES, RICH_MAX_HZ, RICH_MIN_HZ,
};
use id_sync::server_profile::{BackpressureCredit, ChunkHeader, FlowController};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_negative_cache_ttl_and_budget_accounting(
        key in any::<[u8; 32]>(),
        now in 0u64..=1_000_000,
        ttl in 1u64..=3_600,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert_eq!(
            cache.payload_bytes() + cache.remaining_budget_bytes(),
            cache.budget_bytes()
        );
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, now.saturating_add(ttl - 1)));
        prop_assert!(!cache.contains(&key, now.saturating_add(ttl)));

        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn prop_profile_negotiation_wire_enums_roundtrip_all_bytes(b in any::<u8>()) {
        if let Some(profile) = WireProfile::from_wire(b) {
            prop_assert_eq!(profile.wire(), b);
            prop_assert_eq!(profile.capabilities_mask() & !CAP_KNOWN_MASK, 0);
        }
        if let Some(qos) = QosTier::from_wire(b) {
            prop_assert_eq!(qos.wire(), b);
        }
        if let Some(state) = SyncState::from_wire(b) {
            prop_assert_eq!(state.wire(), b);
        }
    }

    #[test]
    fn prop_rich_interpolation_cadence_validation_boundaries(
        target_hz in 0u16..=120,
        tick_rate_hz in 0u16..=120,
        max_extrapolation_ms in 0u16..=1_000,
        jitter_buffer_frames in 0u8..=32,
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
            let interval = cadence.frame_interval_ms();
            prop_assert!(interval >= 1000.0 / f64::from(RICH_MAX_HZ) - 1e-9);
            prop_assert!(interval <= 1000.0 / f64::from(RICH_MIN_HZ) + 1e-9);
        }
    }

    #[test]
    fn prop_server_chunk_header_canonical_roundtrip_and_trailing_rejection(
        stream_id in any::<u64>(),
        chunk_index in any::<u32>(),
        total_chunks in 1u32..=4096,
        total_bytes in 1u64..=16_777_216,
        full_blake3 in any::<[u8; 32]>(),
        chunk_blake3 in any::<[u8; 32]>(),
        trailing in any::<u8>(),
    ) {
        let header = ChunkHeader {
            stream_id,
            chunk_index,
            total_chunks,
            total_bytes,
            full_blake3,
            chunk_blake3,
        };
        let encoded = header.encode_canonical().expect("ChunkHeader must encode");
        let decoded = ChunkHeader::decode_canonical(&encoded).expect("ChunkHeader must decode");
        prop_assert_eq!(decoded, header);

        let mut with_trailing = encoded;
        with_trailing.push(trailing);
        prop_assert!(ChunkHeader::decode_canonical(&with_trailing).is_err());
    }

    #[test]
    fn prop_server_flow_controller_credit_conservation(
        stream_id in any::<u64>(),
        max_window in 64u64..=65_536,
        init_frac in 0u64..=64,
        consume_req in 1u64..=65_536,
        grant_req in 0u64..=1024,
    ) {
        let initial = (max_window / 64) * init_frac;
        let mut fc = FlowController::new(stream_id, initial, max_window)
            .expect("valid FlowController window must succeed");
        prop_assert_eq!(fc.available_credit(), initial);
        prop_assert_eq!(fc.total_granted(), initial);
        prop_assert_eq!(fc.total_consumed(), 0);
        prop_assert!(!fc.is_paused());

        let consume_res = fc.try_consume(consume_req);
        if consume_req <= initial {
            prop_assert!(consume_res.is_ok());
            prop_assert_eq!(fc.total_consumed(), consume_req);
        } else {
            prop_assert!(consume_res.is_err());
            prop_assert_eq!(fc.total_consumed(), 0);
        }
        prop_assert_eq!(fc.total_granted() - fc.total_consumed(), fc.available_credit());

        // Pause prevents consumption even if credit remains
        let pause_credit = BackpressureCredit {
            stream_id,
            grant_bytes: grant_req.min(max_window - fc.available_credit()),
            pause: true,
        };
        fc.apply_credit(&pause_credit).expect("in-window pause credit must apply");
        prop_assert!(fc.is_paused());
        prop_assert_eq!(fc.total_granted() - fc.total_consumed(), fc.available_credit());
        prop_assert!(fc.try_consume(1).is_err());
    }
}

#[test]
fn profile_negotiation_room_id_rejects_empty() {
    assert!(validate_room_id("").is_err());
}
