//! Property-based tests for `wire_frame`, `rich_profile`, and `server_profile`.
//!
//! Run ID: `20261223-101048` (Rank 1 slice `wire_frame_rich_profile_server_profile`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::rich_profile::{
    InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES, PrefetchHint,
    RICH_MAX_HZ, RICH_MIN_HZ,
};
use id_sync::server_profile::{
    BackpressureCredit, ChunkHeader, FlowController, ServerProfileError,
};
use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR, carrier};
use proptest::prelude::*;

fn arb_frame_kind() -> impl Strategy<Value = FrameKind> {
    prop_oneof![
        Just(FrameKind::CapabilityNegotiation),
        Just(FrameKind::Handshake),
        Just(FrameKind::Direct),
        Just(FrameKind::Relayed),
        Just(FrameKind::Control),
        Just(FrameKind::Error),
        Just(FrameKind::Diagnostic),
    ]
}

fn arb_carrier_class() -> impl Strategy<Value = carrier::CarrierClass> {
    prop_oneof![
        Just(carrier::CarrierClass::Stream),
        Just(carrier::CarrierClass::Message),
        Just(carrier::CarrierClass::Text),
    ]
}

proptest! {
    #[test]
    fn wire_frame_roundtrip_and_carrier_wrap_unwrap(
        kind in arb_frame_kind(),
        flags in any::<u8>(),
        sender in any::<[u8; 32]>(),
        recipient in prop::option::of(any::<[u8; 32]>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..=256),
        class in arb_carrier_class(),
    ) {
        prop_assert_eq!(FrameKind::from_wire(kind.wire()), Some(kind));

        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: kind.wire(),
            flags,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            extensions: Vec::new(),
            payload,
        };

        let encoded = frame
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let decoded = FrameV1::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(decoded, frame);

        let wrapped = carrier::wrap(class, &encoded)
            .map_err(|err| TestCaseError::fail(format!("wrap failed: {err}")))?;
        let unwrapped = carrier::unwrap(class, &wrapped)
            .map_err(|err| TestCaseError::fail(format!("unwrap failed: {err}")))?;
        prop_assert_eq!(unwrapped, encoded);
    }

    #[test]
    fn rich_profile_cadence_and_prefetch_validation(
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1u16..=240u16,
        max_extrapolation_ms in 0u16..=MAX_EXTRAPOLATION_MS,
        jitter_buffer_frames in 1u8..=MAX_JITTER_BUFFER_FRAMES,
        bad_hz in prop_oneof![0u16..RICH_MIN_HZ, (RICH_MAX_HZ + 1)..=500u16],
        room_a in "[a-zA-Z0-9_-]{1,20}",
        room_b in "[a-zA-Z0-9_-]{1,20}",
        priority in any::<u8>(),
    ) {
        let valid = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        prop_assert!(valid.validate().is_ok());
        let interval = valid.frame_interval_ms();
        prop_assert!(interval > 0.0 && interval.is_finite());

        let invalid_hz = InterpolationCadence { target_hz: bad_hz, ..valid };
        prop_assert!(invalid_hz.validate().is_err());

        let zero_tick = InterpolationCadence { tick_rate_hz: 0, ..valid };
        prop_assert!(zero_tick.validate().is_err());

        let dup_hint = PrefetchHint {
            room_ids: vec![room_a.clone(), room_a.clone()],
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(dup_hint.validate().is_err());

        if room_a != room_b {
            let distinct_hint = PrefetchHint {
                room_ids: vec![room_a, room_b],
                cabinet_ids: Vec::new(),
                priority,
            };
            prop_assert!(distinct_hint.validate().is_ok());
        }
    }

    #[test]
    fn server_profile_chunk_header_canonical_roundtrip(
        stream_id in any::<u64>(),
        total_chunks in 1u32..=1_000u32,
        chunk_offset in 0u32..1_000u32,
        total_bytes in 1u64..=10_000_000u64,
        full_blake3 in any::<[u8; 32]>(),
        chunk_blake3 in any::<[u8; 32]>(),
        trailing_byte in any::<u8>(),
    ) {
        let header = ChunkHeader {
            stream_id,
            chunk_index: chunk_offset % total_chunks,
            total_chunks,
            total_bytes,
            full_blake3,
            chunk_blake3,
        };

        let encoded = header
            .encode_canonical()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let decoded = ChunkHeader::decode_canonical(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(decoded, header);

        let mut with_trailing = encoded;
        with_trailing.push(trailing_byte);
        prop_assert!(matches!(
            ChunkHeader::decode_canonical(&with_trailing),
            Err(ServerProfileError::InvalidChunkHeader(_))
        ));
    }

    #[test]
    fn server_profile_flow_controller_conserves_credits(
        stream_id in any::<u64>(),
        max_window in 1u64..=100_000u64,
        initial_ratio in 0u64..=100_000u64,
        ops in prop::collection::vec((any::<bool>(), 0u64..=20_000u64, any::<bool>()), 1..=25),
    ) {
        let initial_credit = initial_ratio % (max_window + 1);
        let mut fc = FlowController::new(stream_id, initial_credit, max_window)
            .map_err(|err| TestCaseError::fail(format!("FlowController::new failed: {err}")))?;

        prop_assert_eq!(fc.total_granted(), fc.available_credit() + fc.total_consumed());

        for (is_consume, amount, pause_flag) in ops {
            if is_consume {
                let res = fc.try_consume(amount);
                if fc.is_paused() {
                    prop_assert!(matches!(res, Err(ServerProfileError::Paused { .. })), "expected Err(Paused)");
                } else if amount > fc.available_credit() + if res.is_ok() { amount } else { 0 } {
                    prop_assert!(matches!(res, Err(ServerProfileError::WindowExhausted { .. })), "expected Err(WindowExhausted)");
                }
            } else {
                let credit = BackpressureCredit {
                    stream_id,
                    grant_bytes: amount,
                    pause: pause_flag,
                };
                let _ = fc.apply_credit(&credit);
            }
            // Fundamental conservation invariant holds after every step.
            prop_assert!(fc.available_credit() <= max_window);
            prop_assert_eq!(fc.total_granted(), fc.available_credit() + fc.total_consumed());
        }
    }
}
