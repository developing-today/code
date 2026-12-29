//! Property-based tests for `id_sync::server_profile`:
//! canonical `ChunkHeader` round-trips, out-of-order and duplicate-safe chunk
//! reassembly with BLAKE3 verification, `FlowController` credit conservation,
//! `BulkSyncSession` snapshot-before-delta ordering, and Ed25519 `GpuWorkCommit`
//! signing/verification/ledger admission.

use ed25519_dalek::SigningKey;
use id_sync::profile_negotiation::{
    NegotiatedSession, NegotiationConfig, ProfileSession, SessionRole, WireProfile,
};
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkHeader, ChunkReassembler,
    FlowController, GpuCommitLedger, ReassemblerLimits, ServerProfileError, chunk_payload,
    sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

fn negotiate_server_session(nonce: [u8; 16]) -> Result<NegotiatedSession, TestCaseError> {
    let mut client = match ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Server),
        false,
    ) {
        Ok(s) => s,
        Err(err) => return Err(TestCaseError::fail(format!("client new failed: {err}"))),
    };
    let mut server = match ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    ) {
        Ok(s) => s,
        Err(err) => return Err(TestCaseError::fail(format!("server new failed: {err}"))),
    };
    let hello = match client.start_hello([1u8; 32], Some([2u8; 32]), 1_000, nonce) {
        Ok(f) => f,
        Err(err) => return Err(TestCaseError::fail(format!("start_hello failed: {err}"))),
    };
    let hello_bytes = match hello.encode() {
        Ok(b) => b,
        Err(err) => return Err(TestCaseError::fail(format!("hello encode failed: {err}"))),
    };
    let (srv_session, accept) =
        match server.accept_hello_bytes(&hello_bytes, [2u8; 32], Some([1u8; 32]), 1_001) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(format!("accept_hello failed: {err}"))),
        };
    let accept_bytes = match accept.encode() {
        Ok(b) => b,
        Err(err) => return Err(TestCaseError::fail(format!("accept encode failed: {err}"))),
    };
    let cli_session = match client.handle_response_bytes(&accept_bytes) {
        Ok(s) => s,
        Err(err) => {
            return Err(TestCaseError::fail(format!(
                "handle_response failed: {err}"
            )));
        }
    };
    prop_assert_eq!(cli_session.profile(), srv_session.profile());
    Ok(cli_session)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn chunk_header_canonical_roundtrip_and_trailing_rejection(
        stream_id in any::<u64>(),
        chunk_index in 0u32..1_000,
        total_chunks in 1u32..1_000,
        total_bytes in 1u64..10_000_000,
        full_blake3 in any::<[u8; 32]>(),
        chunk_blake3 in any::<[u8; 32]>(),
        extra in prop::collection::vec(any::<u8>(), 1..8),
    ) {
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
            Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err}"))),
        };
        let decoded = match ChunkHeader::decode_canonical(&encoded) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err}"))),
        };
        prop_assert_eq!(decoded, header);

        let mut trailing = encoded;
        trailing.extend_from_slice(&extra);
        prop_assert!(matches!(
            ChunkHeader::decode_canonical(&trailing),
            Err(ServerProfileError::InvalidChunkHeader(_))
        ));
    }

    #[test]
    fn chunk_payload_reassembles_out_of_order_and_with_duplicates(
        payload in prop::collection::vec(any::<u8>(), 1..2048),
        max_chunk_bytes in 32usize..256,
        stream_id in 1u64..100_000,
        reverse_order in any::<bool>(),
        duplicate_first in any::<bool>(),
        nonce in any::<[u8; 16]>(),
    ) {
        let session = negotiate_server_session(nonce)?;
        let mut frames = match chunk_payload(
            &session,
            [3u8; 32],
            Some([4u8; 32]),
            stream_id,
            1,
            10_000,
            &payload,
            max_chunk_bytes,
        ) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("chunk_payload failed: {err}"))),
        };
        prop_assert!(!frames.is_empty());

        if reverse_order {
            frames.reverse();
        }
        if duplicate_first && frames.len() > 1 {
            let dup = frames[0].clone();
            frames.insert(1, dup);
        }

        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut completed = None;
        for (idx, frame) in frames.iter().enumerate() {
            let now_ms = 10_000u64.saturating_add(u64::try_from(idx).unwrap_or(0));
            match reassembler.ingest_frame(frame, now_ms) {
                Ok(Some(stream)) => {
                    prop_assert!(completed.is_none(), "stream must complete at most once");
                    completed = Some(stream);
                }
                Ok(None) => {}
                Err(err) => return Err(TestCaseError::fail(format!("ingest_frame failed: {err}"))),
            }
        }

        let Some(stream) = completed else {
            return Err(TestCaseError::fail("expected completed ReassembledStream"));
        };
        prop_assert_eq!(stream.stream_id, stream_id);
        prop_assert_eq!(&stream.data, &payload);
        prop_assert_eq!(reassembler.active_streams(), 0);
        prop_assert_eq!(reassembler.buffered_bytes(), 0);
    }

    #[test]
    fn flow_controller_conserves_credits_and_enforces_pause(
        stream_id in 1u64..10_000,
        max_window in 64u64..4_096,
        initial_ratio in 0u64..=100,
        spend in 1u64..512,
    ) {
        let initial = (max_window.saturating_mul(initial_ratio)) / 100;
        let mut fc = match FlowController::new(stream_id, initial, max_window) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("FlowController::new failed: {err}"))),
        };
        prop_assert_eq!(fc.available_credit(), initial);
        prop_assert_eq!(fc.total_granted(), initial);
        prop_assert_eq!(fc.total_consumed(), 0);

        if spend <= initial {
            prop_assert!(fc.try_consume(spend).is_ok());
            prop_assert_eq!(
                fc.available_credit().saturating_add(fc.total_consumed()),
                fc.total_granted()
            );
        } else {
            prop_assert!(
                matches!(
                    fc.try_consume(spend),
                    Err(ServerProfileError::WindowExhausted { .. })
                ),
                "expected WindowExhausted"
            );
        }

        // Pausing blocks sends even if credit remains.
        let pause_credit = BackpressureCredit {
            stream_id,
            grant_bytes: 0,
            pause: true,
        };
        prop_assert!(fc.apply_credit(&pause_credit).is_ok());
        prop_assert!(fc.is_paused());
        prop_assert!(
            matches!(fc.try_consume(1), Err(ServerProfileError::Paused { .. })),
            "expected Paused"
        );
    }

    #[test]
    fn gpu_work_commit_sign_verify_and_ledger_monotonicity(
        worker_seed in any::<[u8; 32]>(),
        work_id in 1u64..100_000,
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        base_epoch in 1u64..1_000,
        result_seq in 1u64..100_000,
        timestamp_ms in 1_000u64..1_000_000_000,
    ) {
        let key = SigningKey::from_bytes(&worker_seed);
        let commit = match sign_gpu_commit(
            &key,
            work_id,
            job_digest,
            output_digest,
            base_epoch,
            result_seq,
            timestamp_ms,
        ) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("sign_gpu_commit failed: {err}"))),
        };
        prop_assert!(verify_gpu_commit(&commit).is_ok());

        let mut tampered = commit.clone();
        tampered.output_digest[0] ^= 0xFF;
        prop_assert!(verify_gpu_commit(&tampered).is_err());

        let mut ledger = GpuCommitLedger::new();
        prop_assert!(ledger.admit(&commit).is_ok());
        // Replay with same result_seq must be rejected.
        prop_assert!(ledger.admit(&commit).is_err());
    }
}

#[test]
fn bulk_sync_session_requires_snapshot_before_delta() {
    let mut session = BulkSyncSession::new(64);
    assert_eq!(session.state(), BulkSyncState::AwaitingSnapshot);
    assert!(session.apply_delta(1, 0, 1).is_err());
    assert!(session.apply_snapshot(1, 10).is_ok());
    assert_eq!(
        session.state(),
        BulkSyncState::Synced {
            epoch: 1,
            head_seq: 10,
        }
    );
    assert!(session.apply_delta(1, 10, 15).is_ok());
    assert!(session.apply_delta(2, 15, 16).is_err());
}
