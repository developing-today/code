//! Cross-module property-based tests for `server_profile`, `profile_negotiation`,
//! `thin_codec`, and `fileops`.
//!
//! Verifies server-profile chunking & out-of-order reassembly vs thin-profile
//! fragmentation refusal, `FlowController` credit conservation, `ThinMessage`
//! wire round-trips and `BulkBackfill` refusal, `FileOps::validate_name` rules,
//! and `GpuCommitLedger` Ed25519 verification & strict sequence monotonicity.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::fileops::FileOps;
use id_sync::profile_negotiation::{
    NegotiatedSession, NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState,
    WireProfile,
};
use id_sync::server_profile::{
    BackpressureCredit, ChunkReassembler, FlowController, GpuCommitLedger, ReassemblerLimits,
    ServerProfileError, chunk_payload, sign_gpu_commit, verify_gpu_commit,
};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinCodecError, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use id_sync::wire_frame::MAX_FRAME_BYTES;
use proptest::prelude::*;

fn negotiate_profile(profile: WireProfile) -> NegotiatedSession {
    let mut srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let mut cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(profile),
        false,
    )
    .unwrap();
    let hello = cli.start_hello([1; 32], None, 1, [9; 16]).unwrap();
    srv.accept_hello_frame(&hello, [2; 32], None, 2).unwrap().0
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Server-profile chunking keeps every frame within `MAX_FRAME_BYTES`, reassembles
    /// byte-for-byte even under reversed delivery order, and thin-profile sessions
    /// refuse fragmentation with `ProfileDisallowed(WireProfile::Thin)`.
    #[test]
    fn prop_server_chunk_reassemble_and_thin_profile_rejection(
        payload in prop::collection::vec(any::<u8>(), 1..16_384),
        max_chunk in 64usize..2_048,
        stream_id in 1u64..10_000,
    ) {
        let srv_session = negotiate_profile(WireProfile::Server);
        let frames = chunk_payload(
            &srv_session,
            [0x11; 32],
            None,
            stream_id,
            0,
            1_000,
            &payload,
            max_chunk,
        )
        .unwrap();
        prop_assert!(!frames.is_empty());
        for f in &frames {
            let encoded = f.encode().unwrap();
            prop_assert!(encoded.len() <= MAX_FRAME_BYTES);
        }

        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut completed = None;
        for f in frames.iter().rev() {
            if let Some(done) = reassembler.ingest_frame(f, 1_000).unwrap() {
                completed = Some(done);
            }
        }
        let done = completed.expect("all chunks ingested must complete stream");
        prop_assert_eq!(done.stream_id, stream_id);
        prop_assert_eq!(done.data.clone(), payload);
        prop_assert_eq!(reassembler.active_streams(), 0);
        prop_assert_eq!(reassembler.buffered_bytes(), 0);

        let thin_session = negotiate_profile(WireProfile::Thin);
        let thin_err = chunk_payload(
            &thin_session,
            [0x11; 32],
            None,
            stream_id,
            0,
            1_000,
            &done.data,
            max_chunk,
        )
        .unwrap_err();
        prop_assert!(matches!(
            thin_err,
            ServerProfileError::ProfileDisallowed(WireProfile::Thin)
        ));
    }

    /// `FlowController` conserves `total_granted == total_consumed + available_credit`
    /// across arbitrary consume/replenish/pause operations and rejects wrong stream IDs
    /// and window overflows.
    #[test]
    fn prop_flow_controller_credit_conservation(
        stream_id in 1u64..1_000,
        max_window in 256u64..65_536,
        init_frac in 0u64..=100,
        ops in prop::collection::vec((0u8..3, 1u64..512), 1..24),
    ) {
        let initial = (max_window * init_frac) / 100;
        let mut fc = FlowController::new(stream_id, initial, max_window).unwrap();

        for (op, amt) in ops {
            match op {
                0 => {
                    let _ = fc.try_consume(amt);
                }
                1 => {
                    let grant = amt.min(max_window - fc.available_credit());
                    let credit = BackpressureCredit {
                        stream_id,
                        grant_bytes: grant,
                        pause: false,
                    };
                    fc.apply_credit(&credit).unwrap();
                }
                _ => {
                    let credit = BackpressureCredit {
                        stream_id,
                        grant_bytes: 0,
                        pause: true,
                    };
                    fc.apply_credit(&credit).unwrap();
                    prop_assert!(fc.is_paused());
                    prop_assert!(fc.try_consume(1).is_err());
                }
            }
            prop_assert_eq!(fc.total_granted(), fc.total_consumed() + fc.available_credit());
            prop_assert!(fc.available_credit() <= max_window);
        }

        // Wrong stream_id fails closed.
        let wrong = BackpressureCredit {
            stream_id: stream_id.wrapping_add(1),
            grant_bytes: 1,
            pause: false,
        };
        prop_assert!(fc.apply_credit(&wrong).is_err());
    }

    /// `encode_thin_frame` -> `decode_thin_frame` round-trips valid `ThinMessage`s within
    /// `THIN_MAX_FRAME_BYTES` and rejects `QosTier::BulkBackfill`.
    #[test]
    fn prop_thin_frame_roundtrip_and_bulk_backfill_refusal(
        room_id in "[a-z0-9_-]{1,24}",
        epoch in 0u64..10_000,
        head_seq in 0u64..100_000,
        stream_id in 0u64..1_000,
        seq in 0u64..1_000,
    ) {
        let msg = ThinMessage::JournalHead {
            room_id: room_id.clone(),
            epoch,
            head_seq,
            sync_state: 0,
        };
        let bytes = encode_thin_frame(
            [0x22; 32],
            stream_id,
            seq,
            12_345,
            QosTier::StateReliable,
            SyncState::Live,
            &msg,
        )
        .unwrap();
        prop_assert!(bytes.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded) = decode_thin_frame(&bytes).unwrap();
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, seq);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(decoded, msg);

        // BulkBackfill QoS is forbidden on the thin profile.
        let err = encode_thin_frame(
            [0x22; 32],
            stream_id,
            seq,
            12_345,
            QosTier::BulkBackfill,
            SyncState::Live,
            &ThinMessage::UnsubscribeRoom { room_id },
        )
        .unwrap_err();
        prop_assert!(matches!(err, ThinCodecError::Invalid(_)));
    }

    /// `FileOps::validate_name` accepts clean filenames and rejects empty/NUL names, while
    /// `GpuCommitLedger` verifies Ed25519 commits, enforces strict `result_seq` monotonicity,
    /// and rejects tampered digests.
    #[test]
    fn prop_fileops_validate_name_and_gpu_commit_ledger_monotonicity(
        clean_name in "[A-Za-z0-9][A-Za-z0-9._-]{0,31}",
        seed in any::<[u8; 32]>(),
        work_id in 1u64..10_000,
        base_epoch in 0u64..100,
        seq1 in 1u64..1_000,
        delta in 1u64..100,
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
    ) {
        prop_assert!(FileOps::validate_name(&clean_name).is_ok());
        prop_assert!(FileOps::validate_name("").is_err());
        prop_assert!(FileOps::validate_name(&format!("{clean_name}\0bad")).is_err(), "condition must hold");

        let sk = SigningKey::from_bytes(&seed);
        let c1 = sign_gpu_commit(&sk, work_id, job_digest, output_digest, base_epoch, seq1, 100)
            .unwrap();
        let c2 = sign_gpu_commit(
            &sk,
            work_id + 1,
            job_digest,
            output_digest,
            base_epoch,
            seq1 + delta,
            200,
        )
        .unwrap();

        verify_gpu_commit(&c1).unwrap();
        let mut ledger = GpuCommitLedger::new();
        ledger.admit(&c1).unwrap();
        // Replaying or regressing result_seq for the same (worker, base_epoch) fails closed.
        prop_assert!(ledger.admit(&c1).is_err());
        ledger.admit(&c2).unwrap();

        // Tampering with output_digest invalidates signature verification.
        let mut tampered = c2;
        tampered.output_digest[0] ^= 0xFF;
        prop_assert!(verify_gpu_commit(&tampered).is_err());
        prop_assert!(ledger.admit(&tampered).is_err());
    }
}
