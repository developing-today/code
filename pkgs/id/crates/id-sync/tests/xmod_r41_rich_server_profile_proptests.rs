//! Cross-module property-based tests for `id_sync::rich_profile` and
//! `id_sync::server_profile` (Run 41, `20261223-232959`, Refs #4406).
//!
//! Covers:
//! - `rich_profile::{encode_rich_frame, decode_rich_frame}` round-trip across
//!   `RichMessage::{Replica, Prefetch, Asset}` under negotiated `Rich` and `Server`
//!   sessions, and `ProfileDisallowed` rejection under `Thin` and `Standard`.
//! - `server_profile::{chunk_payload, ChunkReassembler}` out-of-order reassembly,
//!   idempotent duplicate delivery, BLAKE3 integrity, zero buffered-byte leak, and
//!   timeout eviction.
//! - `server_profile::FlowController` credit conservation, window caps, and pause
//!   semantics across arbitrary grant/consume sequences.
//! - `server_profile::{BulkSyncSession, GpuCommitLedger}` snapshot-before-delta
//!   ordering, monotonic cursor pagination, and Ed25519 GPU commit monotonicity.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::profile_negotiation::{
    NegotiatedSession, NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState,
    WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES,
    PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ, RichMessage, RichProfileError, RichReplicaEnvelope,
    decode_rich_frame, encode_rich_frame,
};
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkReassembler, FlowController,
    GpuCommitLedger, ReassemblerLimits, ServerProfileError, StreamingCursor, chunk_payload,
    sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

fn negotiate_pair(
    client_profile: WireProfile,
    nonce: [u8; 16],
) -> (NegotiatedSession, NegotiatedSession) {
    let mut client = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(client_profile),
        false,
    )
    .unwrap();
    let mut server = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();

    let hello = client
        .start_hello([1u8; 32], Some([2u8; 32]), 1_000, nonce)
        .unwrap();
    let hello_bytes = hello.encode().unwrap();
    let (server_session, accept) = server
        .accept_hello_bytes(&hello_bytes, [2u8; 32], Some([1u8; 32]), 1_001)
        .unwrap();
    let accept_bytes = accept.encode().unwrap();
    let client_session = client.handle_response_bytes(&accept_bytes).unwrap();
    (client_session, server_session)
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn arb_rich_or_server() -> impl Strategy<Value = WireProfile> {
    prop_oneof![Just(WireProfile::Rich), Just(WireProfile::Server)]
}

fn arb_sub_rich() -> impl Strategy<Value = WireProfile> {
    prop_oneof![Just(WireProfile::Thin), Just(WireProfile::Standard)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn rich_frame_roundtrip_under_rich_and_server_and_disallowed_below_rich(
        profile in arb_rich_or_server(),
        disallowed in arb_sub_rich(),
        nonce in any::<[u8; 16]>(),
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        sync_state in arb_sync_state(),
        room_id in "[a-z0-9_-]{1,16}",
        epoch in any::<u64>(),
        base_seq in 0_u64..10_000_u64,
        seq_delta in 0_u64..5_000_u64,
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1_u16..=240_u16,
        max_extrapolation_ms in 0_u16..=MAX_EXTRAPOLATION_MS,
        jitter_buffer_frames in 1_u8..=MAX_JITTER_BUFFER_FRAMES,
        payload in prop::collection::vec(any::<u8>(), 0..=256),
        asset_digest in any::<[u8; 32]>(),
        asset_bytes in 1_u64..=10_000_000_u64,
    ) {
        let (client_sess, server_sess) = negotiate_pair(profile, nonce);
        let (low_sess, _) = negotiate_pair(disallowed, nonce);

        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        let replica = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            base_seq,
            base_seq + seq_delta,
            true,
            sync_state,
            cadence,
            42,
            payload,
        )
        .unwrap();
        let prefetch = PrefetchHint {
            room_ids: vec![room_id.clone()],
            cabinet_ids: vec!["cab-1".to_owned()],
            priority: 5,
        };
        let asset = AssetDescriptor {
            asset_id: format!("asset-{room_id}"),
            blake3_digest: asset_digest,
            url: format!("https://cdn.example.com/assets/{room_id}.bin"),
            byte_len: asset_bytes,
            content_type: "application/octet-stream".to_owned(),
            immutable: true,
        };

        for msg in [
            RichMessage::Replica(replica),
            RichMessage::Prefetch(prefetch),
            RichMessage::Asset(asset),
        ] {
            let wire = encode_rich_frame(
                &client_sess,
                sender,
                None,
                stream_id,
                sequence,
                timestamp_ms,
                QosTier::StateReliable,
                sync_state,
                None,
                &msg,
            )
            .unwrap();
            let (frame, meta, decoded) = decode_rich_frame(&server_sess, &wire).unwrap();
            prop_assert_eq!(frame.sender, sender);
            prop_assert_eq!(frame.stream_id, stream_id);
            prop_assert_eq!(frame.sequence, sequence);
            prop_assert_eq!(meta.profile, profile);
            prop_assert_eq!(meta.sync_state, sync_state);
            prop_assert_eq!(decoded, msg.clone());

            prop_assert!(matches!(
                encode_rich_frame(
                    &low_sess,
                    sender,
                    None,
                    stream_id,
                    sequence,
                    timestamp_ms,
                    QosTier::StateReliable,
                    sync_state,
                    None,
                    &msg,
                ),
                Err(RichProfileError::ProfileDisallowed(p)) if p == disallowed
            ));
        }
    }

    #[test]
    fn server_chunk_payload_reassembles_out_of_order_with_duplicates_and_evicts_expired(
        nonce in any::<[u8; 16]>(),
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        data in prop::collection::vec(any::<u8>(), 1..=3_000),
        max_chunk_bytes in 64_usize..=512_usize,
        reverse_order in any::<bool>(),
    ) {
        let (server_sess, _) = negotiate_pair(WireProfile::Server, nonce);
        let frames = chunk_payload(
            &server_sess,
            sender,
            None,
            stream_id,
            10,
            1_000,
            &data,
            max_chunk_bytes,
        )
        .unwrap();
        prop_assert!(!frames.is_empty());

        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut order: Vec<usize> = (0..frames.len()).collect();
        if reverse_order {
            order.reverse();
        }

        let mut completed = None;
        for (step, &idx) in order.iter().enumerate() {
            let res = reassembler.ingest_frame(&frames[idx], 2_000).unwrap();
            if step + 1 < order.len() {
                prop_assert!(res.is_none());
                // Idempotent duplicate of an already-received chunk must not complete early.
                let dup = reassembler.ingest_frame(&frames[idx], 2_000).unwrap();
                prop_assert!(dup.is_none());
            } else {
                completed = res;
            }
        }

        let stream = completed.unwrap();
        prop_assert_eq!(stream.stream_id, stream_id);
        prop_assert_eq!(stream.data, data.clone());
        prop_assert_eq!(stream.blake3_digest, *blake3::hash(&data).as_bytes());
        prop_assert_eq!(reassembler.buffered_bytes(), 0);
        prop_assert_eq!(reassembler.active_streams(), 0);

        // If >1 chunk, ingesting only chunk 0 and advancing past stream_timeout_ms evicts it.
        if frames.len() > 1 {
            let limits = ReassemblerLimits {
                stream_timeout_ms: 500,
                ..ReassemblerLimits::default()
            };
            let mut expiring = ChunkReassembler::new(limits);
            prop_assert!(expiring.ingest_frame(&frames[0], 1_000).unwrap().is_none());
            prop_assert_eq!(expiring.active_streams(), 1);
            prop_assert_eq!(expiring.evict_expired(1_500), 1);
            prop_assert_eq!(expiring.active_streams(), 0);
            prop_assert_eq!(expiring.buffered_bytes(), 0);
        }
    }

    #[test]
    fn server_flow_controller_conserves_credits_and_enforces_pause(
        stream_id in any::<u64>(),
        max_window in 1_u64..=100_000_u64,
        init_frac in 0_u64..=100_u64,
        ops in prop::collection::vec((any::<bool>(), 0_u64..=5_000_u64, any::<bool>()), 1..=25),
    ) {
        let initial_credit = (max_window.saturating_mul(init_frac)) / 100;
        let mut fc = FlowController::new(stream_id, initial_credit, max_window).unwrap();

        for (is_grant, amount, pause) in ops {
            if is_grant {
                let credit = BackpressureCredit {
                    stream_id,
                    grant_bytes: amount,
                    pause,
                };
                let will_fit = fc.available_credit().checked_add(amount).is_some_and(|n| n <= max_window);
                let res = fc.apply_credit(&credit);
                prop_assert_eq!(res.is_ok(), will_fit);
                if will_fit {
                    prop_assert_eq!(fc.is_paused(), pause);
                }
            } else {
                // Judge against the PRE-consume state: production
                // try_consume (server_profile.rs:658) checks paused, then
                // bytes > available_credit; reading available_credit after
                // a successful consume would misclassify Ok as exhausted.
                let paused_before = fc.is_paused();
                let available_before = fc.available_credit();
                let res = fc.try_consume(amount);
                if paused_before {
                    prop_assert_eq!(res, Err(ServerProfileError::Paused { stream_id }));
                } else if amount > available_before {
                    prop_assert!(matches!(res, Err(ServerProfileError::WindowExhausted { .. })), "expected WindowExhausted");
                } else {
                    prop_assert!(res.is_ok());
                }
            }
            prop_assert!(fc.available_credit() <= max_window);
            prop_assert_eq!(fc.total_granted(), fc.total_consumed() + fc.available_credit());
        }
    }

    #[test]
    fn server_bulk_sync_session_and_gpu_commit_ledger_invariants(
        worker_seed in any::<[u8; 32]>(),
        epoch in 1_u64..=1_000_u64,
        snap_seq in 0_u64..=5_000_u64,
        delta_inc in 0_u64..=1_000_u64,
        total_items in 1_u64..=200_u64,
        page_limit in 1_u32..=64_u32,
        token in any::<[u8; 32]>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        seq1 in 1_u64..=10_000_u64,
        seq_step in 1_u64..=1_000_u64,
    ) {
        let mut session = BulkSyncSession::new(page_limit);
        prop_assert_eq!(session.state(), BulkSyncState::AwaitingSnapshot);
        // Delta before snapshot must fail closed.
        prop_assert!(session.apply_delta(epoch, 0, 1).is_err());

        session.apply_snapshot(epoch, snap_seq).unwrap();
        prop_assert_eq!(
            session.state(),
            BulkSyncState::Synced {
                epoch,
                head_seq: snap_seq,
            }
        );

        let next_seq = snap_seq + delta_inc;
        session.apply_delta(epoch, snap_seq, next_seq).unwrap();
        prop_assert_eq!(
            session.state(),
            BulkSyncState::Synced {
                epoch,
                head_seq: next_seq,
            }
        );

        // Open and drain a streaming cursor monotonically.
        let cursor = StreamingCursor {
            cursor_id: 1,
            token,
            frontier_seq: next_seq,
            offset: 0,
            limit: page_limit,
            has_more: true,
        };
        session.open_cursor(cursor).unwrap();

        let mut offset = 0_u64;
        loop {
            let updated = session
                .advance_cursor(1, token, offset, page_limit, total_items)
                .unwrap();
            prop_assert!(updated.offset > offset || total_items == 0);
            prop_assert!(updated.offset <= total_items);
            offset = updated.offset;
            if !updated.has_more {
                prop_assert_eq!(offset, total_items);
                break;
            }
        }
        // Exhausted cursor is removed.
        prop_assert!(session.advance_cursor(1, token, offset, page_limit, total_items).is_err());

        // GpuCommitLedger enforces Ed25519 validity and strict monotonicity.
        let key = SigningKey::from_bytes(&worker_seed);
        let c1 = sign_gpu_commit(&key, 1, job_digest, output_digest, epoch, seq1, 10_000).unwrap();
        verify_gpu_commit(&c1).unwrap();

        let mut ledger = GpuCommitLedger::new();
        ledger.admit(&c1).unwrap();
        // Replay at same seq must fail.
        prop_assert!(ledger.admit(&c1).is_err());

        // Advancing seq succeeds; tampered output fails verification.
        let c2 = sign_gpu_commit(&key, 2, job_digest, output_digest, epoch, seq1 + seq_step, 10_001).unwrap();
        let mut tampered = c2.clone();
        tampered.output_digest[0] ^= 0xFF;
        prop_assert!(verify_gpu_commit(&tampered).is_err());
        prop_assert!(ledger.admit(&tampered).is_err());
        ledger.admit(&c2).unwrap();
    }
}
