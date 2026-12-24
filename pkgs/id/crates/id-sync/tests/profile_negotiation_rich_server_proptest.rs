#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based integration tests covering `profile_negotiation`, `rich_profile`,
//! and `server_profile` in `id-sync`.

use ed25519_dalek::SigningKey;
use id_sync::profile_negotiation::{
    CAP_KNOWN_MASK, InterestScope, MAX_ROOM_ID_LEN, NegotiatedSession, NegotiationConfig,
    ProfileSession, QosTier, SessionRole, SyncState, WireProfile, validate_room_id,
};
use id_sync::rich_profile::{
    InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_ROOMS,
    PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ, RichMessage, RichReplicaEnvelope, decode_rich_frame,
    encode_rich_frame,
};
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, ChunkHeader, ChunkReassembler, FlowController,
    GpuCommitLedger, ReassemblerLimits, ServerProfileError, StreamingCursor, chunk_payload,
    sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

fn profile_strategy() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Standard),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
    ]
}

fn qos_strategy() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
        Just(QosTier::BulkBackfill),
    ]
}

fn sync_state_strategy() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn valid_room_id_strategy() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-zA-Z0-9_-]{1,32}").unwrap()
}

fn negotiate_pair(
    client_profile: WireProfile,
    nonce: [u8; 16],
    ts_ms: u64,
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
    let hello = client.start_hello([1_u8; 32], None, ts_ms, nonce).unwrap();
    let hello_bytes = hello.encode().unwrap();
    let (server_session, accept) = server
        .accept_hello_bytes(&hello_bytes, [2_u8; 32], None, ts_ms.saturating_add(1))
        .unwrap();
    let accept_bytes = accept.encode().unwrap();
    let client_session = client.handle_response_bytes(&accept_bytes).unwrap();
    (client_session, server_session)
}

proptest! {
    #[test]
    fn wire_enums_biject_and_reject_out_of_range(byte in any::<u8>()) {
        match WireProfile::from_wire(byte) {
            Some(p) => {
                prop_assert!(byte <= 3);
                prop_assert_eq!(p.wire(), byte);
                prop_assert_eq!(p.capabilities_mask() & !CAP_KNOWN_MASK, 0);
            }
            None => prop_assert!(byte > 3),
        }
        match QosTier::from_wire(byte) {
            Some(q) => {
                prop_assert!(byte <= 3);
                prop_assert_eq!(q.wire(), byte);
                prop_assert_eq!(q.priority_rank(), byte);
            }
            None => prop_assert!(byte > 3),
        }
        match SyncState::from_wire(byte) {
            Some(s) => {
                prop_assert!(byte <= 2);
                prop_assert_eq!(s.wire(), byte);
                let expected_badge = match s {
                    SyncState::Live => "",
                    SyncState::Stale => "~",
                    SyncState::OfflineAuthored => "*",
                };
                prop_assert_eq!(s.badge_suffix(), expected_badge);
            }
            None => prop_assert!(byte > 2),
        }
    }

    #[test]
    fn profile_limits_and_capabilities_are_monotonic_and_handshake_succeeds(
        profile in profile_strategy(),
        nonce in any::<[u8; 16]>(),
        ts_ms in 1_000_u64..10_000_000,
    ) {
        let profiles = [
            WireProfile::Thin,
            WireProfile::Standard,
            WireProfile::Rich,
            WireProfile::Server,
        ];
        for pair in profiles.windows(2) {
            let lo = pair[0];
            let hi = pair[1];
            prop_assert!(lo.limits().max_frame_bytes <= hi.limits().max_frame_bytes);
            prop_assert!(lo.limits().max_rooms <= hi.limits().max_rooms);
            prop_assert!(lo.limits().max_extensions <= hi.limits().max_extensions);
            prop_assert!(lo.limits().max_tlv_bytes <= hi.limits().max_tlv_bytes);
            prop_assert_eq!(lo.capabilities_mask() & hi.capabilities_mask(), lo.capabilities_mask());
        }

        let (client_sess, server_sess) = negotiate_pair(profile, nonce, ts_ms);
        prop_assert_eq!(client_sess.profile(), profile);
        prop_assert_eq!(server_sess.profile(), profile);
        prop_assert_eq!(client_sess.nonce(), nonce);
        prop_assert_eq!(server_sess.nonce(), nonce);
        prop_assert_eq!(client_sess.capabilities(), server_sess.capabilities());
    }

    #[test]
    fn interest_scope_canonical_roundtrip_and_room_validation(
        room in valid_room_id_strategy(),
        extra_rooms in proptest::collection::vec(valid_room_id_strategy(), 1..=5),
    ) {
        prop_assert!(validate_room_id(&room).is_ok());
        prop_assert!(validate_room_id("").is_err());
        prop_assert!(validate_room_id(&"a".repeat(MAX_ROOM_ID_LEN + 1)).is_err());
        prop_assert!(validate_room_id(&format!("{room} space")).is_err(), "condition must hold");

        let single = InterestScope::SingleRoom(room);
        let encoded = single.encode_canonical().unwrap();
        prop_assert_eq!(InterestScope::decode_canonical(&encoded).unwrap(), single.clone());
        prop_assert!(single.validate_for_profile(WireProfile::Thin).is_ok());
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Thin).is_err());
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Standard).is_ok());

        // Deduplicated Rooms scope round-trips cleanly.
        let mut unique = extra_rooms;
        unique.sort();
        unique.dedup();
        let multi = InterestScope::Rooms(unique);
        let multi_enc = multi.encode_canonical().unwrap();
        prop_assert_eq!(InterestScope::decode_canonical(&multi_enc).unwrap(), multi);
    }

    #[test]
    fn rich_cadence_and_replica_roundtrip_and_profile_gate(
        target_hz in 0_u16..120,
        tick_rate_hz in 0_u16..120,
        max_extrapolation_ms in 0_u16..900,
        jitter_buffer_frames in 0_u8..32,
        room in valid_room_id_strategy(),
        epoch in 1_u64..1000,
        base_seq in 0_u64..1000,
        delta in 0_u64..500,
        payload in proptest::collection::vec(any::<u8>(), 0..256),
        qos in qos_strategy(),
        sync_state in sync_state_strategy(),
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

        let valid_cadence = InterpolationCadence {
            target_hz: 60,
            tick_rate_hz: 60,
            max_extrapolation_ms: 150,
            jitter_buffer_frames: 4,
        };
        let env = RichReplicaEnvelope::new(
            room.clone(),
            epoch,
            base_seq,
            base_seq + delta,
            false,
            sync_state,
            valid_cadence,
            4,
            payload,
        )
        .unwrap();

        let (rich_client, rich_server) = negotiate_pair(WireProfile::Rich, [9_u8; 16], 10_000);
        let msg = RichMessage::Replica(env.clone());
        let wire = encode_rich_frame(
            &rich_client,
            [3_u8; 32],
            None,
            7,
            1,
            10_001,
            qos,
            sync_state,
            Some(InterestScope::SingleRoom(room)),
            &msg,
        )
        .unwrap();
        let (_frame, meta, decoded) = decode_rich_frame(&rich_server, &wire).unwrap();
        prop_assert_eq!(meta.profile, WireProfile::Rich);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(decoded, msg);

        // Standard profile must refuse rich frames.
        let (std_client, _) = negotiate_pair(WireProfile::Standard, [4_u8; 16], 10_000);
        prop_assert!(
            encode_rich_frame(
                &std_client,
                [3_u8; 32],
                None,
                7,
                1,
                10_001,
                qos,
                sync_state,
                None,
                &RichMessage::Replica(env),
            )
            .is_err()
        );
    }

    #[test]
    fn prefetch_hint_rejects_duplicates_and_oversized_rooms(
        room in valid_room_id_strategy(),
        priority in any::<u8>(),
    ) {
        let dup = PrefetchHint {
            room_ids: vec![room.clone(), room],
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(dup.validate().is_err());

        let too_many = PrefetchHint {
            room_ids: (0..=MAX_PREFETCH_ROOMS).map(|i| format!("room-{i}")).collect(),
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(too_many.validate().is_err());
    }

    #[test]
    fn server_chunking_out_of_order_and_duplicate_reassembly(
        payload in proptest::collection::vec(any::<u8>(), 1..16_384),
        max_chunk_bytes in 64_usize..1024,
        stream_id in 1_u64..100_000,
    ) {
        let (server_a, _server_b) = negotiate_pair(WireProfile::Server, [7_u8; 16], 50_000);
        let chunks = chunk_payload(
            &server_a,
            [5_u8; 32],
            None,
            stream_id,
            10,
            50_001,
            &payload,
            max_chunk_bytes,
        )
        .unwrap();
        prop_assert!(!chunks.is_empty());

        // Deliver in reverse order, repeating chunk 0 if multiple chunks exist.
        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut order: Vec<usize> = (0..chunks.len()).rev().collect();
        if chunks.len() > 1 {
            order.insert(1, chunks.len() - 1);
        }

        let mut completed = None;
        for (step, idx) in order.into_iter().enumerate() {
            let res = reassembler
                .ingest_frame(&chunks[idx], 50_001 + step as u64)
                .unwrap();
            if let Some(stream) = res {
                completed = Some(stream);
            }
        }
        let stream = completed.expect("reassembler must complete once all chunks arrive");
        prop_assert_eq!(stream.stream_id, stream_id);
        prop_assert_eq!(stream.data, payload);
        prop_assert_eq!(reassembler.active_streams(), 0);
        prop_assert_eq!(reassembler.buffered_bytes(), 0);
    }

    #[test]
    fn chunk_header_canonical_roundtrip_and_trailing_rejected(
        stream_id in any::<u64>(),
        chunk_index in 0_u32..1024,
        total_chunks in 1_u32..1024,
        total_bytes in 1_u64..1_000_000,
        full_blake3 in any::<[u8; 32]>(),
        chunk_blake3 in any::<[u8; 32]>(),
        extra_byte in any::<u8>(),
    ) {
        let header = ChunkHeader {
            stream_id,
            chunk_index,
            total_chunks,
            total_bytes,
            full_blake3,
            chunk_blake3,
        };
        let mut encoded = header.encode_canonical().unwrap();
        prop_assert_eq!(ChunkHeader::decode_canonical(&encoded).unwrap(), header);
        encoded.push(extra_byte);
        prop_assert!(ChunkHeader::decode_canonical(&encoded).is_err());
    }

    #[test]
    fn flow_controller_conserves_credits_and_enforces_pause(
        stream_id in 1_u64..1000,
        max_window in 100_u64..10_000,
        initial_ratio in 0_u64..=100,
        ops in proptest::collection::vec((any::<bool>(), 0_u64..500, any::<bool>()), 1..25),
    ) {
        let initial_credit = (max_window * initial_ratio) / 100;
        let mut fc = FlowController::new(stream_id, initial_credit, max_window).unwrap();

        for (is_grant, amount, pause) in ops {
            if is_grant {
                let credit = BackpressureCredit {
                    stream_id,
                    grant_bytes: amount,
                    pause,
                };
                let _ = fc.apply_credit(&credit);
            } else {
                let res = fc.try_consume(amount);
                if fc.is_paused() {
                    prop_assert!(matches!(res, Err(ServerProfileError::Paused { .. })), "expected Paused");
                }
            }
            prop_assert!(fc.available_credit() <= max_window);
            prop_assert_eq!(fc.total_consumed() + fc.available_credit(), fc.total_granted());
        }
    }

    #[test]
    fn bulk_sync_cursor_and_gpu_commit_ledger_invariants(
        worker_seed in any::<[u8; 32]>(),
        work_id in any::<u64>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        base_epoch in 1_u64..100,
        seq1 in 1_u64..10_000,
        seq_step in 1_u64..100,
        token in any::<[u8; 32]>(),
    ) {
        // BulkSyncSession requires snapshot before delta and enforces cursor token match.
        let mut bulk = BulkSyncSession::new(64);
        prop_assert!(bulk.apply_delta(base_epoch, 0, 1).is_err());
        bulk.apply_snapshot(base_epoch, 10).unwrap();
        bulk.apply_delta(base_epoch, 10, 15).unwrap();
        let cursor = StreamingCursor {
            cursor_id: 1,
            token,
            frontier_seq: 15,
            offset: 0,
            limit: 16,
            has_more: true,
        };
        bulk.open_cursor(cursor).unwrap();
        let next = bulk.advance_cursor(1, token, 0, 16, 40).unwrap();
        prop_assert_eq!(next.offset, 16);
        prop_assert!(next.has_more);
        let mut bad_token = token;
        bad_token[0] ^= 0xFF;
        prop_assert!(bulk.advance_cursor(1, bad_token, 16, 16, 40).is_err());

        // GpuWorkCommit signing + strict verification + monotonic ledger admission.
        let key = SigningKey::from_bytes(&worker_seed);
        let c1 = sign_gpu_commit(&key, work_id, job_digest, output_digest, base_epoch, seq1, 1000).unwrap();
        verify_gpu_commit(&c1).unwrap();

        let mut forged = c1.clone();
        forged.signature[0] ^= 0x01;
        prop_assert!(verify_gpu_commit(&forged).is_err());

        let mut ledger = GpuCommitLedger::new();
        ledger.admit(&c1).unwrap();
        // Replay at same seq fails closed.
        prop_assert!(ledger.admit(&c1).is_err());
        // Strictly higher seq succeeds.
        let c2 = sign_gpu_commit(
            &key,
            work_id.wrapping_add(1),
            job_digest,
            output_digest,
            base_epoch,
            seq1 + seq_step,
            1001,
        )
        .unwrap();
        ledger.admit(&c2).unwrap();
    }
}
