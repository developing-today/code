//! Cross-module property-based tests for `server_profile`, `rich_profile`, and `replay`.
//!
//! Producer batch `20261223-210344` (Rank #1, seed `7ef97319344cc0fb`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::replay;
use id_sync::rich_profile::{
    InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_ROOMS,
    PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ,
};
use id_sync::server_profile::{
    BackpressureCredit, ChunkHeader, FlowController, GpuCommitLedger, sign_gpu_commit,
    verify_gpu_commit,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn server_profile_chunk_header_canonical_roundtrip_and_trailing_rejection(
        stream_id in any::<u64>(),
        total_chunks in 1u32..512,
        idx_frac in 0u32..512,
        total_bytes in 1u64..1_000_000,
        full_blake3 in any::<[u8; 32]>(),
        chunk_blake3 in any::<[u8; 32]>(),
        trailing_byte in any::<u8>(),
    ) {
        let header = ChunkHeader {
            stream_id,
            chunk_index: idx_frac % total_chunks,
            total_chunks,
            total_bytes,
            full_blake3,
            chunk_blake3,
        };
        let encoded = header.encode_canonical().expect("chunk header encodes");
        let decoded = ChunkHeader::decode_canonical(&encoded).expect("chunk header decodes");
        prop_assert_eq!(&decoded, &header);

        let mut with_trailing = encoded;
        with_trailing.push(trailing_byte);
        prop_assert!(ChunkHeader::decode_canonical(&with_trailing).is_err());
    }

    #[test]
    fn server_profile_flow_controller_credit_conservation_and_pause(
        stream_id in 1u64..10_000,
        max_window in 64u64..65_536,
        init_frac in 0u64..=100,
        consume_frac in 0u64..=100,
        grant_more in 1u64..1024,
    ) {
        let initial = max_window * init_frac / 100;
        let mut fc = FlowController::new(stream_id, initial, max_window)
            .expect("valid flow controller");
        prop_assert_eq!(fc.available_credit(), initial);
        prop_assert_eq!(fc.total_granted(), initial);
        prop_assert_eq!(fc.total_consumed(), 0);
        prop_assert!(!fc.is_paused());

        let to_consume = initial * consume_frac / 100;
        if to_consume > 0 {
            prop_assert!(fc.try_consume(to_consume).is_ok());
            prop_assert_eq!(fc.total_consumed(), to_consume);
            prop_assert_eq!(fc.available_credit() + fc.total_consumed(), fc.total_granted());
        }

        // Consuming more than available must fail and preserve state.
        let before_avail = fc.available_credit();
        prop_assert!(fc.try_consume(before_avail + 1).is_err());
        prop_assert_eq!(fc.available_credit(), before_avail);

        // Pausing blocks consumption even when credit is available.
        let pause_credit = BackpressureCredit {
            stream_id,
            grant_bytes: grant_more.min(max_window.saturating_sub(fc.available_credit())),
            pause: true,
        };
        prop_assert!(fc.apply_credit(&pause_credit).is_ok());
        prop_assert!(fc.is_paused());
        prop_assert!(fc.try_consume(1).is_err());

        // Wrong stream_id is rejected.
        let wrong_stream = BackpressureCredit {
            stream_id: stream_id.wrapping_add(1),
            grant_bytes: 1,
            pause: false,
        };
        prop_assert!(fc.apply_credit(&wrong_stream).is_err());
    }

    #[test]
    fn server_profile_gpu_commit_sign_verify_and_monotonic_ledger(
        worker_seed in any::<[u8; 32]>(),
        work_id in any::<u64>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        base_epoch in 1u64..1000,
        seq1 in 1u64..5000,
        delta in 1u64..500,
        ts in 1u64..1_000_000,
    ) {
        let sk = SigningKey::from_bytes(&worker_seed);
        let c1 = sign_gpu_commit(&sk, work_id, job_digest, output_digest, base_epoch, seq1, ts)
            .expect("commit 1 signs");
        prop_assert!(verify_gpu_commit(&c1).is_ok());

        let mut tampered = c1.clone();
        tampered.work_id = tampered.work_id.wrapping_add(1);
        prop_assert!(verify_gpu_commit(&tampered).is_err());

        let mut ledger = GpuCommitLedger::new();
        prop_assert!(ledger.admit(&c1).is_ok());
        // Replay of same seq must be rejected.
        prop_assert!(ledger.admit(&c1).is_err());

        let c2 = sign_gpu_commit(
            &sk,
            work_id.wrapping_add(1),
            job_digest,
            output_digest,
            base_epoch,
            seq1 + delta,
            ts + 10,
        )
        .expect("commit 2 signs");
        prop_assert!(ledger.admit(&c2).is_ok());
    }

    #[test]
    fn rich_profile_cadence_prefetch_and_replay_alpn_invariants(
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1u16..240,
        max_extrapolation_ms in 0u16..=MAX_EXTRAPOLATION_MS,
        jitter_buffer_frames in 1u8..=MAX_JITTER_BUFFER_FRAMES,
        room_count in 0usize..=MAX_PREFETCH_ROOMS,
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
        prop_assert!(interval > 0.0 && interval <= 1000.0 / f64::from(RICH_MIN_HZ) + 0.001);

        let mut bad_cadence = cadence;
        bad_cadence.target_hz = RICH_MAX_HZ + 1;
        prop_assert!(bad_cadence.validate().is_err());

        let hint = PrefetchHint {
            room_ids: (0..room_count).map(|i| format!("room-{i}")).collect(),
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(hint.validate().is_ok());

        let too_many = PrefetchHint {
            room_ids: (0..=MAX_PREFETCH_ROOMS).map(|i| format!("room-{i}")).collect(),
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(too_many.validate().is_err());

        prop_assert_eq!(replay::ALPN, b"/id/replay/1");
    }
}
