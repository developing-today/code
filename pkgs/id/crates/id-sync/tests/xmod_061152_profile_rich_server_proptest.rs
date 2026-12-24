//! Property-based tests for `profile_negotiation`, `rich_profile`, and `server_profile`
//! wire enums, interest scopes, cadence bounds, flow control, and GPU work commit ledgers.

use ed25519_dalek::SigningKey;
use id_sync::profile_negotiation::{
    InterestScope, NegotiationConfig, QosTier, SyncState, WireProfile, validate_room_id,
};
use id_sync::rich_profile::{
    InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES, PrefetchHint,
    RICH_MAX_HZ, RICH_MIN_HZ,
};
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkHeader, FlowController,
    GpuCommitLedger, sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

fn arb_profile() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Standard),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
    ]
}

proptest! {
    #[test]
    fn wire_profile_qos_and_sync_state_wire_roundtrip(
        raw in any::<u8>(),
        profile in arb_profile(),
        room in "[a-z0-9_-]{1,24}",
    ) {
        prop_assert_eq!(WireProfile::from_wire(profile.wire()), Some(profile));
        if raw > 3 {
            prop_assert_eq!(WireProfile::from_wire(raw), None);
            prop_assert_eq!(QosTier::from_wire(raw), None);
        }
        if raw > 2 {
            prop_assert_eq!(SyncState::from_wire(raw), None);
        }
        for tier in [
            QosTier::ControlCritical,
            QosTier::StateReliable,
            QosTier::PresenceBestEffort,
            QosTier::BulkBackfill,
        ] {
            prop_assert_eq!(QosTier::from_wire(tier.wire()), Some(tier));
            prop_assert_eq!(tier.priority_rank(), tier.wire());
        }
        for state in [SyncState::Live, SyncState::Stale, SyncState::OfflineAuthored] {
            prop_assert_eq!(SyncState::from_wire(state.wire()), Some(state));
        }

        prop_assert!(validate_room_id(&room).is_ok());
        prop_assert!(validate_room_id("").is_err());

        let scope = InterestScope::SingleRoom(room);
        prop_assert!(scope.validate_for_profile(profile).is_ok());
        let encoded = match scope.encode_canonical() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode scope: {err}"))),
        };
        let decoded = match InterestScope::decode_canonical(&encoded) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("decode scope: {err}"))),
        };
        prop_assert_eq!(decoded, scope);

        // Global interest is disallowed on Thin, allowed on non-Thin.
        if profile == WireProfile::Thin {
            prop_assert!(InterestScope::Global.validate_for_profile(profile).is_err());
        } else {
            prop_assert!(InterestScope::Global.validate_for_profile(profile).is_ok());
        }

        let cfg = NegotiationConfig::for_profile(profile);
        prop_assert!(cfg.validate().is_ok());
    }

    #[test]
    fn rich_profile_cadence_and_prefetch_validation(
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1_u16..=RICH_MAX_HZ,
        max_extrapolation_ms in 0_u16..=MAX_EXTRAPOLATION_MS,
        jitter_buffer_frames in 1_u8..=MAX_JITTER_BUFFER_FRAMES,
        rooms in prop::collection::vec("[a-z0-9_-]{1,16}", 0..6),
        cabinets in prop::collection::vec("[a-z0-9_-]{1,16}", 0..6),
        priority in any::<u8>(),
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        prop_assert!(cadence.validate().is_ok());
        let interval = cadence.frame_interval_ms();
        prop_assert!(interval > 0.0 && interval.is_finite());

        let bad_hz = InterpolationCadence {
            target_hz: RICH_MAX_HZ.saturating_add(1),
            ..cadence
        };
        prop_assert!(bad_hz.validate().is_err());

        let bad_extrap = InterpolationCadence {
            max_extrapolation_ms: MAX_EXTRAPOLATION_MS.saturating_add(1),
            ..cadence
        };
        prop_assert!(bad_extrap.validate().is_err());

        // Production PrefetchHint::validate rejects duplicate ids
        // (rich_profile.rs validate_unique_ids); dedupe the generated lists.
        let mut rooms = rooms;
        rooms.sort();
        rooms.dedup();
        let mut cabinets = cabinets;
        cabinets.sort();
        cabinets.dedup();
        let hint = PrefetchHint {
            room_ids: rooms,
            cabinet_ids: cabinets,
            priority,
        };
        prop_assert!(hint.validate().is_ok());
    }

    #[test]
    fn server_profile_chunk_header_flow_controller_and_gpu_ledger(
        stream_id in 1_u64..10_000_u64,
        total_chunks in 1_u32..64_u32,
        chunk_index_raw in 0_u32..64_u32,
        total_bytes in 1_u64..1_000_000_u64,
        full_blake3 in prop::array::uniform32(any::<u8>()),
        chunk_blake3 in prop::array::uniform32(any::<u8>()),
        initial_credit in 100_u64..10_000_u64,
        consume_bytes in 1_u64..100_u64,
        seed in prop::array::uniform32(any::<u8>()),
        work_id in any::<u64>(),
        base_epoch in 0_u64..1000_u64,
        seq1 in 1_u64..10_000_u64,
        seq_delta in 1_u64..1000_u64,
        timestamp_ms in any::<u64>(),
    ) {
        let chunk_index = chunk_index_raw % total_chunks;
        let header = ChunkHeader {
            stream_id,
            chunk_index,
            total_chunks,
            total_bytes,
            full_blake3,
            chunk_blake3,
        };
        let encoded = match header.encode_canonical() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode ChunkHeader: {err}"))),
        };
        let decoded = match ChunkHeader::decode_canonical(&encoded) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("decode ChunkHeader: {err}"))),
        };
        prop_assert_eq!(decoded, header);

        let max_window = initial_credit.saturating_mul(2);
        let mut fc = match FlowController::new(stream_id, initial_credit, max_window) {
            Ok(fc) => fc,
            Err(err) => return Err(TestCaseError::fail(format!("FlowController::new: {err}"))),
        };
        prop_assert_eq!(fc.available_credit(), initial_credit);
        prop_assert!(!fc.is_paused());
        prop_assert!(fc.try_consume(consume_bytes).is_ok());
        prop_assert_eq!(fc.available_credit(), initial_credit - consume_bytes);
        prop_assert_eq!(fc.total_consumed(), consume_bytes);

        let pause_credit = BackpressureCredit {
            stream_id,
            grant_bytes: 0,
            pause: true,
        };
        prop_assert!(fc.apply_credit(&pause_credit).is_ok());
        prop_assert!(fc.is_paused());
        prop_assert!(fc.try_consume(1).is_err());

        let mut bulk = BulkSyncSession::new(64);
        prop_assert_eq!(bulk.state(), BulkSyncState::AwaitingSnapshot);
        prop_assert!(bulk.apply_snapshot(base_epoch, seq1).is_ok());

        let key = SigningKey::from_bytes(&seed);
        let c1 = match sign_gpu_commit(
            &key,
            work_id,
            full_blake3,
            chunk_blake3,
            base_epoch,
            seq1,
            timestamp_ms,
        ) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("sign_gpu_commit c1: {err}"))),
        };
        prop_assert!(verify_gpu_commit(&c1).is_ok());

        let mut ledger = GpuCommitLedger::new();
        prop_assert!(ledger.admit(&c1).is_ok());
        // Replay at same result_seq must be refused.
        prop_assert!(ledger.admit(&c1).is_err());

        // Strictly increasing result_seq must succeed.
        let c2 = match sign_gpu_commit(
            &key,
            work_id.wrapping_add(1),
            full_blake3,
            chunk_blake3,
            base_epoch,
            seq1.saturating_add(seq_delta),
            timestamp_ms.saturating_add(1),
        ) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("sign_gpu_commit c2: {err}"))),
        };
        prop_assert!(ledger.admit(&c2).is_ok());

        // Tampering output_digest invalidates strict verification.
        let mut bad = c2;
        bad.output_digest[0] ^= 0xFF;
        prop_assert!(verify_gpu_commit(&bad).is_err());
    }
}
