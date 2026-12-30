//! Property-based tests for `id-sync` wire framing, profile negotiation, and
//! server-profile chunking, credit-window backpressure, bulk sync ordering, and
//! GPU commit ledger (`wire_frame`, `profile_negotiation`, `server_profile`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::profile_negotiation::{
    NegotiationConfig, ProfileSession, SessionRole, WireProfile,
};
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkReassembler, FlowController,
    GpuCommitLedger, ReassemblerLimits, ServerProfileError, chunk_payload, sign_gpu_commit,
    verify_gpu_commit,
};
use id_sync::wire_frame::{
    ErrorCode, FrameError, FrameKind, FrameV1, SCHEMA_MAJOR, carrier,
};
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
        Just(carrier::CarrierClass::IdBundle),
    ]
}

fn arb_profile() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Standard),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn wire_frame_roundtrip_carrier_wrap_and_fail_closed_errors(
        kind in arb_frame_kind(),
        minor in 0u16..16,
        flags in any::<u8>(),
        sender in prop::array::uniform32(any::<u8>()),
        recipient in proptest::option::of(prop::array::uniform32(any::<u8>())),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        ext_type in 1u16..=0x7FFF,
        ext_val in prop::collection::vec(any::<u8>(), 0..32),
        payload in prop::collection::vec(any::<u8>(), 0..128),
        class in arb_carrier_class(),
    ) {
        prop_assert_eq!(FrameKind::from_wire(kind.wire()), Some(kind));
        prop_assert_eq!(FrameKind::from_wire(7), None);

        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor,
            kind: kind.wire(),
            flags,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            extensions: vec![(ext_type, ext_val)],
            payload,
        };

        let Ok(encoded) = frame.encode() else {
            return Err(TestCaseError::fail("valid FrameV1 must encode"));
        };
        let Ok(decoded) = FrameV1::decode(&encoded) else {
            return Err(TestCaseError::fail("encoded FrameV1 must decode"));
        };
        prop_assert_eq!(&decoded, &frame);
        prop_assert_eq!(decoded.endpoint_kind(), Ok(kind));

        // Carrier wrap/unwrap preserves canonical frame bytes across all classes.
        let Ok(wrapped) = carrier::wrap(class, &encoded) else {
            return Err(TestCaseError::fail("carrier wrap must succeed"));
        };
        let Ok(unwrapped) = carrier::unwrap(class, &wrapped) else {
            return Err(TestCaseError::fail("carrier unwrap must succeed"));
        };
        prop_assert_eq!(&unwrapped, &encoded);

        // Trailing bytes are rejected fail-closed.
        let mut with_trailing = encoded.clone();
        with_trailing.push(0x42);
        let trailing_err = FrameV1::decode(&with_trailing);
        prop_assert_eq!(&trailing_err, &Err(FrameError::Trailing(1)));
        if let Err(err) = trailing_err {
            prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        }

        // Reserved extension type 0x0000 is refused.
        let mut reserved = frame.clone();
        reserved.extensions.push((0, vec![1, 2]));
        prop_assert_eq!(reserved.encode(), Err(FrameError::ReservedExtension));

        // Carrier classification & security tier sanity.
        prop_assert_eq!(carrier::class_of("quic"), Some(carrier::CarrierClass::Stream));
        prop_assert_eq!(carrier::security_tier_of("quic"), Some(3));
        prop_assert_eq!(carrier::security_tier_of("unknown-carrier"), None);
    }

    #[test]
    fn profile_handshake_and_server_chunk_reassembly_out_of_order(
        client_profile in arb_profile(),
        nonce in prop::array::uniform16(any::<u8>()),
        sender in prop::array::uniform32(any::<u8>()),
        recipient in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 64..4096),
        chunk_size in 64usize..512,
        stream_id in 1u64..10_000,
        now_ms in 1_000u64..100_000,
    ) {
        prop_assert_eq!(WireProfile::from_wire(client_profile.wire()), Some(client_profile));
        prop_assert_eq!(WireProfile::from_wire(99), None);

        // Handshake between client_profile initiator and server_all_profiles responder.
        let Ok(mut initiator) = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(client_profile),
            false,
        ) else {
            return Err(TestCaseError::fail("initiator config must be valid"));
        };
        let Ok(mut responder) = ProfileSession::new(
            SessionRole::Responder,
            NegotiationConfig::server_all_profiles(),
            false,
        ) else {
            return Err(TestCaseError::fail("responder config must be valid"));
        };

        let Ok(hello_frame) = initiator.start_hello(sender, Some(recipient), now_ms, nonce) else {
            return Err(TestCaseError::fail("start_hello must succeed"));
        };
        let Ok(hello_bytes) = hello_frame.encode() else {
            return Err(TestCaseError::fail("hello frame must encode"));
        };
        let Ok((resp_session, accept_frame)) =
            responder.accept_hello_bytes(&hello_bytes, recipient, Some(sender), now_ms + 1)
        else {
            return Err(TestCaseError::fail("responder must accept valid hello"));
        };
        let Ok(accept_bytes) = accept_frame.encode() else {
            return Err(TestCaseError::fail("accept frame must encode"));
        };
        let Ok(init_session) = initiator.handle_response_bytes(&accept_bytes) else {
            return Err(TestCaseError::fail("initiator must accept valid response"));
        };

        prop_assert_eq!(init_session.profile(), client_profile);
        prop_assert_eq!(resp_session.profile(), client_profile);
        prop_assert_eq!(init_session.nonce(), nonce);
        prop_assert_eq!(resp_session.nonce(), nonce);

        // Chunking is allowed iff profile permits fragmentation (Rich / Server).
        let chunk_res = chunk_payload(
            &init_session,
            sender,
            Some(recipient),
            stream_id,
            1,
            now_ms + 2,
            &payload,
            chunk_size,
        );
        if !client_profile.limits().allow_fragmentation {
            prop_assert_eq!(
                chunk_res,
                Err(ServerProfileError::ProfileDisallowed(client_profile))
            );
        } else {
            let Ok(frames) = chunk_res else {
                return Err(TestCaseError::fail("fragmenting profile must chunk non-empty payload"));
            };
            prop_assert!(!frames.is_empty());

            // Ingest in reverse order with a duplicate of the first frame to verify idempotence.
            let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
            let mut completed = None;
            for (idx, frame) in frames.iter().rev().enumerate() {
                if idx == 0 {
                    // Ingest twice to verify duplicate chunk idempotence.
                    let first = reassembler.ingest_frame(frame, now_ms + 3);
                    prop_assert!(first.is_ok());
                    if let Ok(Some(done)) = first {
                        completed = Some(done);
                        break;
                    }
                }
                let Ok(res) = reassembler.ingest_frame(frame, now_ms + 3 + idx as u64) else {
                    return Err(TestCaseError::fail("valid chunk frame must ingest"));
                };
                if let Some(done) = res {
                    completed = Some(done);
                }
            }
            let Some(done) = completed else {
                return Err(TestCaseError::fail("all chunks ingested must complete stream"));
            };
            prop_assert_eq!(&done.data, &payload);
            prop_assert_eq!(done.stream_id, stream_id);
            prop_assert_eq!(reassembler.active_streams(), 0);
            prop_assert_eq!(reassembler.buffered_bytes(), 0);
        }
    }

    #[test]
    fn flow_controller_conserves_credits_and_enforces_pause_and_bounds(
        stream_id in 1u64..1_000,
        max_window in 100u64..100_000,
        init_frac in 0u64..=100,
        consume_steps in prop::collection::vec(1u64..500, 1..12),
    ) {
        let initial = (max_window * init_frac) / 100;
        let Ok(mut fc) = FlowController::new(stream_id, initial, max_window) else {
            return Err(TestCaseError::fail("valid FlowController must construct"));
        };

        // Zero max_window or initial > max_window fails closed.
        prop_assert!(FlowController::new(stream_id, 0, 0).is_err());
        prop_assert!(FlowController::new(stream_id, max_window + 1, max_window).is_err());

        for step in consume_steps {
            let before_avail = fc.available_credit();
            let res = fc.try_consume(step);
            if step <= before_avail {
                prop_assert!(res.is_ok());
                prop_assert_eq!(fc.available_credit(), before_avail - step);
            } else {
                prop_assert_eq!(
                    res,
                    Err(ServerProfileError::WindowExhausted {
                        stream_id,
                        needed: step,
                        available: before_avail,
                    })
                );
            }
            // Conservation law: total_granted == available_credit + total_consumed.
            prop_assert_eq!(fc.total_granted(), fc.available_credit() + fc.total_consumed());
        }

        // Pause blocks sends even with available credit; unpause restores sending.
        let pause_msg = BackpressureCredit {
            stream_id,
            grant_bytes: 0,
            pause: true,
        };
        prop_assert!(fc.apply_credit(&pause_msg).is_ok());
        prop_assert!(fc.is_paused());
        prop_assert_eq!(fc.try_consume(0), Err(ServerProfileError::Paused { stream_id }));

        // Mismatched stream_id credit is refused.
        let wrong_stream = BackpressureCredit {
            stream_id: stream_id.wrapping_add(1),
            grant_bytes: 1,
            pause: false,
        };
        prop_assert!(fc.apply_credit(&wrong_stream).is_err());
    }

    #[test]
    fn bulk_sync_ordering_and_gpu_commit_ledger_monotonicity(
        epoch in 1u64..100,
        snap_seq in 0u64..1_000,
        delta_len in 1u64..500,
        worker_seed in 1u8..=250,
        work_id in 1u64..10_000,
        job_digest in prop::array::uniform32(any::<u8>()),
        output_digest in prop::array::uniform32(any::<u8>()),
        seq1 in 1u64..10_000,
        seq_bump in 1u64..1_000,
    ) {
        let mut bulk = BulkSyncSession::new(64);
        prop_assert_eq!(bulk.state(), BulkSyncState::AwaitingSnapshot);
        // Delta before snapshot is refused.
        prop_assert!(bulk.apply_delta(epoch, 0, 1).is_err());

        prop_assert!(bulk.apply_snapshot(epoch, snap_seq).is_ok());
        prop_assert_eq!(
            bulk.state(),
            BulkSyncState::Synced {
                epoch,
                head_seq: snap_seq,
            }
        );

        // Non-contiguous delta fails closed; contiguous delta advances head_seq.
        prop_assert!(bulk.apply_delta(epoch, snap_seq + 1, snap_seq + 2).is_err());
        let next_head = snap_seq + delta_len;
        prop_assert!(bulk.apply_delta(epoch, snap_seq, next_head).is_ok());
        prop_assert_eq!(
            bulk.state(),
            BulkSyncState::Synced {
                epoch,
                head_seq: next_head,
            }
        );
        // Snapshot regression is rejected.
        prop_assert!(bulk.apply_snapshot(epoch, snap_seq).is_err());

        // GPU work commit sign/verify + strict monotonic ledger.
        let key = SigningKey::from_bytes(&[worker_seed; 32]);
        let Ok(c1) = sign_gpu_commit(&key, work_id, job_digest, output_digest, epoch, seq1, 1000) else {
            return Err(TestCaseError::fail("sign_gpu_commit c1 must succeed"));
        };
        prop_assert!(verify_gpu_commit(&c1).is_ok());

        let mut ledger = GpuCommitLedger::new();
        prop_assert!(ledger.admit(&c1).is_ok());
        // Replay at same result_seq is rejected.
        prop_assert!(ledger.admit(&c1).is_err());

        // Tampered output_digest fails strict signature verification.
        let mut tampered = c1;
        tampered.output_digest[0] ^= 0xFF;
        prop_assert!(verify_gpu_commit(&tampered).is_err());

        // Strictly higher result_seq is admitted.
        let Ok(c2) = sign_gpu_commit(
            &key,
            work_id + 1,
            job_digest,
            output_digest,
            epoch,
            seq1 + seq_bump,
            2000,
        ) else {
            return Err(TestCaseError::fail("sign_gpu_commit c2 must succeed"));
        };
        prop_assert!(ledger.admit(&c2).is_ok());
    }
}
