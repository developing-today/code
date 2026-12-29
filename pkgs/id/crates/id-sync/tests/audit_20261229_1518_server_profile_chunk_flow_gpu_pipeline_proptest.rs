//! Cross-module property-based tests for the `id-sync` `server` wire profile:
//! `ProfileSession` negotiation, payload chunking and out-of-order reassembly,
//! credit-conserving flow control, bulk sync cursor progression, and monotonic
//! Ed25519 GPU work commit admission (`server_profile` + `profile_negotiation`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::profile_negotiation::{
    NegotiatedSession, NegotiationConfig, ProfileSession, SessionRole, WireProfile,
};
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkReassembler, FlowController,
    GpuCommitLedger, ReassemblerLimits, ServerProfileError, StreamingCursor, chunk_payload,
    sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

fn negotiate_session(profile: WireProfile, nonce: [u8; 16]) -> NegotiatedSession {
    let mut initiator = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(profile),
        false,
    )
    .expect("initiator");
    let mut responder = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .expect("responder");

    let client_key = [1u8; 32];
    let server_key = [2u8; 32];
    let hello = initiator
        .start_hello(client_key, Some(server_key), 1_000, nonce)
        .expect("start_hello");
    let (_server_active, accept) = responder
        .accept_hello_frame(&hello, server_key, Some(client_key), 1_001)
        .expect("accept_hello_frame");
    initiator
        .handle_response_frame(&accept)
        .expect("handle_response_frame")
}

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes.fill(seed.wrapping_add(17));
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(7).wrapping_add(3);
    SigningKey::from_bytes(&bytes)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_server_session_chunk_and_reassemble_any_order(
        nonce in any::<[u8; 16]>(),
        sender in any::<[u8; 32]>(),
        stream_id in 1u64..=1_000u64,
        data in prop::collection::vec(any::<u8>(), 1..=2_048),
        max_chunk in 64usize..=512usize,
        reverse_order in any::<bool>(),
    ) {
        let server_sess = negotiate_session(WireProfile::Server, nonce);
        prop_assert_eq!(server_sess.profile(), WireProfile::Server);

        let mut frames = chunk_payload(
            &server_sess,
            sender,
            None,
            stream_id,
            1,
            10_000,
            &data,
            max_chunk,
        )
        .expect("chunk_payload succeeds");
        prop_assert!(!frames.is_empty());

        if reverse_order {
            frames.reverse();
        }

        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut completed = None;
        for (idx, frame) in frames.iter().enumerate() {
            let res = reassembler
                .ingest_frame(frame, 10_000 + idx as u64)
                .expect("ingest chunk");
            if idx + 1 < frames.len() {
                prop_assert!(res.is_none());
            } else {
                completed = res;
            }
        }

        let stream = completed.expect("final chunk completes stream");
        prop_assert_eq!(stream.stream_id, stream_id);
        prop_assert_eq!(stream.data, data.clone());
        prop_assert_eq!(stream.blake3_digest, *blake3::hash(&data).as_bytes());
        prop_assert_eq!(stream.total_chunks as usize, frames.len());
        prop_assert_eq!(reassembler.active_streams(), 0);
        prop_assert_eq!(reassembler.buffered_bytes(), 0);

        // Thin profile forbids fragmentation.
        let thin_sess = negotiate_session(WireProfile::Thin, nonce);
        let thin_err = chunk_payload(
            &thin_sess,
            sender,
            None,
            stream_id,
            1,
            10_000,
            &data,
            max_chunk,
        );
        prop_assert_eq!(thin_err, Err(ServerProfileError::ProfileDisallowed(WireProfile::Thin)));
    }

    #[test]
    fn prop_flow_controller_credit_conservation_and_pause(
        stream_id in 1u64..=100u64,
        max_window in 128u64..=8_192u64,
        init_frac in 0u64..=128u64,
        consumes in prop::collection::vec(1u64..=256u64, 1..=12),
    ) {
        let initial = init_frac.min(max_window);
        let mut fc = FlowController::new(stream_id, initial, max_window).expect("valid fc");
        prop_assert_eq!(fc.available_credit(), initial);
        prop_assert!(!fc.is_paused());

        for amt in consumes {
            if amt <= fc.available_credit() {
                prop_assert!(fc.try_consume(amt).is_ok());
            } else {
                prop_assert!(fc.try_consume(amt).is_err());
                // Grant bounded refill without exceeding max_window.
                let room = max_window.saturating_sub(fc.available_credit());
                let grant = room.min(amt);
                if grant > 0 {
                    fc.apply_credit(&BackpressureCredit {
                        stream_id,
                        grant_bytes: grant,
                        pause: false,
                    })
                    .expect("valid grant");
                }
            }
            prop_assert_eq!(
                fc.total_granted(),
                fc.total_consumed().saturating_add(fc.available_credit())
            );
            prop_assert!(fc.available_credit() <= max_window);
        }

        // Pausing blocks consumption even when credit is available.
        let room = max_window.saturating_sub(fc.available_credit());
        fc.apply_credit(&BackpressureCredit {
            stream_id,
            grant_bytes: room.min(16),
            pause: true,
        })
        .expect("pause credit");
        prop_assert!(fc.is_paused());
        prop_assert!(fc.try_consume(1).is_err());
    }

    #[test]
    fn prop_bulk_sync_session_snapshot_delta_and_cursor_pagination(
        epoch in 1u64..=50u64,
        snap_seq in 1u64..=500u64,
        delta_step in 1u64..=100u64,
        total_items in 1u64..=60u64,
        page_limit in 1u32..=20u32,
        token in any::<[u8; 32]>(),
    ) {
        let mut sess = BulkSyncSession::new(64);
        prop_assert_eq!(sess.state(), BulkSyncState::AwaitingSnapshot);

        // Delta and cursor fail closed before snapshot.
        prop_assert!(sess.apply_delta(epoch, 0, 1).is_err());
        let cursor = StreamingCursor {
            cursor_id: 1,
            token,
            frontier_seq: snap_seq,
            offset: 0,
            limit: page_limit,
            has_more: true,
        };
        prop_assert!(sess.open_cursor(cursor.clone()).is_err());

        // Apply snapshot then contiguous delta.
        sess.apply_snapshot(epoch, snap_seq).expect("apply snapshot");
        let next_seq = snap_seq.saturating_add(delta_step);
        sess.apply_delta(epoch, snap_seq, next_seq).expect("apply contiguous delta");
        prop_assert_eq!(
            sess.state(),
            BulkSyncState::Synced {
                epoch,
                head_seq: next_seq,
            }
        );
        // Wrong epoch or non-contiguous base_seq fails.
        prop_assert!(sess.apply_delta(epoch + 1, next_seq, next_seq + 1).is_err());
        prop_assert!(sess.apply_delta(epoch, snap_seq, next_seq + 1).is_err());

        // Open cursor and paginate to completion.
        sess.open_cursor(cursor).expect("open cursor");

        // Wrong token is rejected.
        let mut bad_token = token;
        bad_token[0] ^= 0xFF;
        prop_assert!(sess.advance_cursor(1, bad_token, 0, page_limit, total_items).is_err());

        let mut offset = 0u64;
        let mut pages = 0usize;
        loop {
            let updated = sess
                .advance_cursor(1, token, offset, page_limit, total_items)
                .expect("advance cursor");
            pages += 1;
            prop_assert!(pages <= (total_items as usize) + 1);
            prop_assert!(updated.offset >= offset);
            offset = updated.offset;
            if !updated.has_more {
                prop_assert_eq!(offset, total_items);
                break;
            }
        }
    }

    #[test]
    fn prop_gpu_commit_signing_and_monotonic_ledger(
        worker_seed in 1u8..=40u8,
        base_epoch in 1u64..=100u64,
        seq1 in 1u64..=500u64,
        step in 1u64..=500u64,
        job_digest in any::<[u8; 32]>(),
        out_digest in any::<[u8; 32]>(),
    ) {
        let key = key_from_seed(worker_seed);
        let c1 = sign_gpu_commit(&key, 1, job_digest, out_digest, base_epoch, seq1, 10_000)
            .expect("sign c1");
        prop_assert!(verify_gpu_commit(&c1).is_ok());

        // Tampering with output_digest invalidates signature.
        let mut tampered = c1.clone();
        tampered.output_digest[0] ^= 0x01;
        prop_assert!(verify_gpu_commit(&tampered).is_err());

        let mut ledger = GpuCommitLedger::new();
        prop_assert!(ledger.admit(&c1).is_ok());
        // Replay at same seq is rejected.
        prop_assert!(ledger.admit(&c1).is_err());

        // Strictly advancing seq succeeds.
        let c2 = sign_gpu_commit(
            &key,
            2,
            job_digest,
            out_digest,
            base_epoch,
            seq1.saturating_add(step),
            10_001,
        )
        .expect("sign c2");
        prop_assert!(ledger.admit(&c2).is_ok());
    }
}
