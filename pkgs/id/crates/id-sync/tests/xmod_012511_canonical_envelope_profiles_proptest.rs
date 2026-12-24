#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `canonical_envelope`, `profile_negotiation`,
//! `rich_profile`, and `server_profile`.

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CapabilityChainV1, ENV_VERSION, EnvelopeFieldsV1, PayloadV1,
    ReplyRouteV1, open_frame,
};
use id_sync::profile_negotiation::{
    NegotiatedSession, NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState,
    WireProfile,
};
use id_sync::rich_profile::{
    InterpolationCadence, RichMessage, RichProfileError, RichReplicaEnvelope, decode_rich_frame,
    encode_rich_frame,
};
use id_sync::server_profile::{
    BackpressureCredit, ChunkReassembler, FlowController, GpuCommitLedger, ReassemblerLimits,
    chunk_payload, sign_gpu_commit, verify_gpu_commit,
};
use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

fn negotiate_session(profile: WireProfile, nonce: [u8; 16]) -> NegotiatedSession {
    let cfg = NegotiationConfig::for_profile(profile);
    let mut initiator = ProfileSession::new(SessionRole::Initiator, cfg.clone(), false).unwrap();
    let mut responder = ProfileSession::new(SessionRole::Responder, cfg, false).unwrap();
    let hello = initiator
        .start_hello([1u8; 32], Some([2u8; 32]), 1_000, nonce)
        .unwrap();
    let hello_bytes = hello.encode().unwrap();
    let (resp_session, accept) = responder
        .accept_hello_bytes(&hello_bytes, [2u8; 32], Some([1u8; 32]), 1_001)
        .unwrap();
    let accept_bytes = accept.encode().unwrap();
    let init_session = initiator.handle_response_bytes(&accept_bytes).unwrap();
    assert_eq!(init_session, resp_session);
    init_session
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn canonical_envelope_sign_frame_roundtrip_and_reply_route_binding(
        key_seed in any::<[u8; 32]>(),
        env_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        payload_bytes in prop::collection::vec(any::<u8>(), 0..256),
        route_addr in prop::collection::vec(any::<u8>(), 1..32),
        nonce in any::<u64>(),
        now_ms in 10_000u64..1_000_000u64,
        with_route in any::<bool>(),
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let issuer = signing_key.verifying_key().to_bytes();
        let route = if with_route {
            Some(ReplyRouteV1 {
                adapter: "https-sse".to_owned(),
                address: route_addr,
                min_security_tier: 0,
                correlation: Some(vec![7, 8]),
            })
        } else {
            None
        };
        let route_hash = route.as_ref().map(|r| r.hash().unwrap());

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id: env_id,
            issuer,
            audience: AudienceV1::World(world_id),
            reply_route_hash: route_hash,
            capability_proof: CapabilityChainV1 {
                root_issuer: issuer,
                root_scope: vec!["world:act".to_owned()],
                root_expires_at_ms: now_ms + 60_000,
                links: Vec::new(),
            },
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms: now_ms,
            expires_at_ms: now_ms + 30_000,
            replay_nonce: nonce,
            payload: PayloadV1::Inline(payload_bytes),
        };

        let signed = fields.sign(&signing_key).unwrap();
        signed.verify().unwrap();

        let base_frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: issuer,
            recipient: Some(world_id),
            stream_id: 1,
            sequence: 1,
            timestamp_ms: now_ms,
            extensions: Vec::new(),
            payload: Vec::new(),
        };

        let wire_bytes = signed.to_frame(base_frame.clone(), route.as_ref()).unwrap();
        let (opened_env, opened_route) = open_frame(&wire_bytes).unwrap();
        prop_assert_eq!(&opened_env, &signed);
        prop_assert_eq!(&opened_route, &route);

        // Dropping or adding a mismatched route must fail closed at to_frame.
        let wrong_route = if with_route {
            None
        } else {
            Some(ReplyRouteV1 {
                adapter: "https-sse".to_owned(),
                address: vec![9, 9],
                min_security_tier: 0,
                correlation: None,
            })
        };
        prop_assert!(signed.to_frame(base_frame, wrong_route.as_ref()).is_err());
    }

    #[test]
    fn profile_negotiation_and_rich_frame_roundtrip(
        nonce in any::<[u8; 16]>(),
        epoch in 1u64..1000u64,
        base_seq in 0u64..500u64,
        delta in 0u64..200u64,
        entity_count in 0u32..500u32,
        payload in prop::collection::vec(any::<u8>(), 0..512),
        use_server in any::<bool>(),
    ) {
        let profile = if use_server {
            WireProfile::Server
        } else {
            WireProfile::Rich
        };
        let session = negotiate_session(profile, nonce);
        let cadence = InterpolationCadence {
            target_hz: 60,
            tick_rate_hz: 30,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 2,
        };
        let env = RichReplicaEnvelope::new(
            "room-alpha".to_owned(),
            epoch,
            base_seq,
            base_seq + delta,
            false,
            SyncState::Live,
            cadence,
            entity_count,
            payload,
        )
        .unwrap();
        let msg = RichMessage::Replica(env);

        let encoded = encode_rich_frame(
            &session,
            [3u8; 32],
            Some([4u8; 32]),
            10,
            1,
            5_000,
            QosTier::StateReliable,
            SyncState::Live,
            None,
            &msg,
        )
        .unwrap();

        let (_frame, meta, decoded) = decode_rich_frame(&session, &encoded).unwrap();
        prop_assert_eq!(meta.profile, profile);
        prop_assert_eq!(decoded.clone(), msg);

        // Thin profile must fail closed when attempting to encode a rich frame.
        let thin_session = negotiate_session(WireProfile::Thin, nonce);
        let err = encode_rich_frame(
            &thin_session,
            [3u8; 32],
            Some([4u8; 32]),
            10,
            1,
            5_000,
            QosTier::StateReliable,
            SyncState::Live,
            None,
            &decoded,
        );
        prop_assert!(matches!(err, Err(RichProfileError::ProfileDisallowed(WireProfile::Thin))));
    }

    #[test]
    fn server_profile_chunk_reassembly_any_permutation_and_flow_control(
        nonce in any::<[u8; 16]>(),
        data in prop::collection::vec(any::<u8>(), 1..4096),
        chunk_size in 64usize..512usize,
        stream_id in 1u64..1000u64,
        reverse_order in any::<bool>(),
        initial_credit in 500u64..5000u64,
    ) {
        let session = negotiate_session(WireProfile::Server, nonce);
        let mut frames = chunk_payload(
            &session,
            [5u8; 32],
            Some([6u8; 32]),
            stream_id,
            1,
            10_000,
            &data,
            chunk_size,
        )
        .unwrap();
        prop_assert!(!frames.is_empty());

        if reverse_order {
            frames.reverse();
        }

        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut completed = None;
        for (i, frame) in frames.iter().enumerate() {
            let res = reassembler.ingest_frame(frame, 10_000 + i as u64).unwrap();
            if res.is_some() {
                completed = res;
            }
        }
        let assembled = completed.expect("reassembler completes after all chunks");
        prop_assert_eq!(assembled.stream_id, stream_id);
        prop_assert_eq!(&assembled.data, &data);
        prop_assert_eq!(assembled.blake3_digest, *blake3::hash(&data).as_bytes());
        prop_assert_eq!(reassembler.active_streams(), 0);
        prop_assert_eq!(reassembler.buffered_bytes(), 0);

        // FlowController enforces credit accounting and pause state.
        let mut fc = FlowController::new(stream_id, initial_credit, initial_credit * 4).unwrap();
        prop_assert_eq!(fc.available_credit(), initial_credit);
        let spend = (data.len() as u64).min(initial_credit);
        fc.try_consume(spend).unwrap();
        prop_assert_eq!(fc.total_consumed(), spend);
        prop_assert_eq!(fc.available_credit(), initial_credit - spend);

        fc.apply_credit(&BackpressureCredit {
            stream_id,
            grant_bytes: 0,
            pause: true,
        })
        .unwrap();
        prop_assert!(fc.is_paused());
        prop_assert!(fc.try_consume(1).is_err());
    }

    #[test]
    fn server_profile_gpu_commit_sign_verify_and_monotonic_ledger(
        worker_seed in any::<[u8; 32]>(),
        job_digest in any::<[u8; 32]>(),
        out_digest in any::<[u8; 32]>(),
        base_epoch in 1u64..100u64,
        seq1 in 1u64..500u64,
        step in 1u64..500u64,
        ts_ms in 1_000u64..1_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&worker_seed);
        let c1 = sign_gpu_commit(&key, 1, job_digest, out_digest, base_epoch, seq1, ts_ms).unwrap();
        let c2 = sign_gpu_commit(&key, 2, job_digest, out_digest, base_epoch, seq1 + step, ts_ms + 1).unwrap();
        verify_gpu_commit(&c1).unwrap();
        verify_gpu_commit(&c2).unwrap();

        let mut tampered = c1.clone();
        tampered.work_id = tampered.work_id.wrapping_add(1);
        prop_assert!(verify_gpu_commit(&tampered).is_err());

        let mut ledger = GpuCommitLedger::new();
        ledger.admit(&c1).unwrap();
        // Replaying same seq fails closed.
        prop_assert!(ledger.admit(&c1).is_err());
        // Strictly higher seq succeeds.
        ledger.admit(&c2).unwrap();
    }
}
