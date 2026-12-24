//! Property-based tests for `profile_negotiation`, `rich_profile`,
//! and `server_profile`.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_sync::profile_negotiation::{
    InterestScope, NegotiatedSession, NegotiationConfig, NegotiationError, ProfileSession, QosTier,
    SessionRole, SyncState, WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES,
    PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ, RichMessage, RichProfileError, RichReplicaEnvelope,
    decode_rich_frame, encode_rich_frame,
};
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, ChunkReassembler, FlowController, GpuCommitLedger,
    ReassemblerLimits, ServerProfileError, chunk_payload, sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

fn negotiate_session(
    client_profile: WireProfile,
    client_sender: [u8; 32],
    server_sender: [u8; 32],
    nonce: [u8; 16],
) -> NegotiatedSession {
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
        .start_hello(client_sender, Some(server_sender), 1_000, nonce)
        .unwrap();
    let (_, accept) = server
        .accept_hello_bytes(
            &hello.encode().unwrap(),
            server_sender,
            Some(client_sender),
            1_001,
        )
        .unwrap();
    client
        .handle_response_bytes(&accept.encode().unwrap())
        .unwrap()
}

proptest! {
    #[test]
    fn profile_negotiation_and_interest_scope_invariants(
        client_sender in any::<[u8; 32]>(),
        server_sender in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
        room in "[a-z0-9_-]{1,24}",
        profile_idx in 0usize..4,
    ) {
        let profiles = [WireProfile::Thin, WireProfile::Standard, WireProfile::Rich, WireProfile::Server];
        let p = profiles[profile_idx];
        let session = negotiate_session(p, client_sender, server_sender, nonce);
        prop_assert_eq!(session.profile(), p);
        prop_assert_eq!(session.nonce(), nonce);

        // InterestScope::Global is forbidden on Thin, allowed on Standard+
        let global = InterestScope::Global;
        if p == WireProfile::Thin {
            prop_assert!(matches!(
                global.validate_for_profile(p),
                Err(NegotiationError::InterestViolation(_))
            ));
        } else {
            prop_assert!(global.validate_for_profile(p).is_ok());
        }

        // Canonical encode/decode roundtrip for SingleRoom
        let single = InterestScope::SingleRoom(room);
        let bytes = single.encode_canonical().unwrap();
        prop_assert_eq!(InterestScope::decode_canonical(&bytes).unwrap(), single);
    }

    #[test]
    fn rich_profile_replica_and_asset_roundtrip_and_disallowed_on_thin(
        client_sender in any::<[u8; 32]>(),
        server_sender in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
        room_id in "[a-z0-9_-]{1,20}",
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        max_extrap in 0u16..=MAX_EXTRAPOLATION_MS,
        jitter in 1u8..=MAX_JITTER_BUFFER_FRAMES,
        payload in prop::collection::vec(any::<u8>(), 1..128),
        digest in any::<[u8; 32]>(),
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz: 60,
            max_extrapolation_ms: max_extrap,
            jitter_buffer_frames: jitter,
        };
        prop_assert!(cadence.validate().is_ok());

        let env = RichReplicaEnvelope::new(
            room_id.clone(),
            1,
            0,
            1,
            true,
            SyncState::Live,
            cadence,
            4,
            payload,
        ).unwrap();
        let msg = RichMessage::Replica(env);

        let rich_sess = negotiate_session(WireProfile::Rich, client_sender, server_sender, nonce);
        let wire = encode_rich_frame(
            &rich_sess,
            client_sender,
            Some(server_sender),
            1,
            1,
            2_000,
            QosTier::StateReliable,
            SyncState::Live,
            Some(InterestScope::SingleRoom(room_id.clone())),
            &msg,
        ).unwrap();
        let (_, _, decoded) = decode_rich_frame(&rich_sess, &wire).unwrap();
        prop_assert_eq!(decoded, msg.clone());

        // Thin session refuses RichMessage encoding
        let thin_sess = negotiate_session(WireProfile::Thin, client_sender, server_sender, nonce);
        prop_assert!(matches!(
            encode_rich_frame(
                &thin_sess,
                client_sender,
                Some(server_sender),
                1,
                1,
                2_000,
                QosTier::StateReliable,
                SyncState::Live,
                Some(InterestScope::SingleRoom(room_id)),
                &msg,
            ),
            Err(RichProfileError::ProfileDisallowed(WireProfile::Thin))
        ));

        // AssetDescriptor requires https://
        let bad_asset = AssetDescriptor {
            asset_id: "mesh-1".to_owned(),
            blake3_digest: digest,
            url: "http://insecure.example/mesh.bin".to_owned(),
            byte_len: 1024,
            content_type: "application/octet-stream".to_owned(),
            immutable: true,
        };
        prop_assert!(matches!(bad_asset.validate(), Err(RichProfileError::InvalidAsset(_))));

        // PrefetchHint deduplication rejects duplicate rooms
        let dup_prefetch = PrefetchHint {
            room_ids: vec!["r1".to_owned(), "r1".to_owned()],
            cabinet_ids: vec![],
            priority: 1,
        };
        prop_assert!(matches!(dup_prefetch.validate(), Err(RichProfileError::InvalidPrefetch(_))));
    }

    #[test]
    fn server_profile_chunk_reassembly_flow_control_bulk_sync_and_gpu_commit(
        sender in any::<[u8; 32]>(),
        recipient in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
        worker_seed in any::<[u8; 32]>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        data in prop::collection::vec(any::<u8>(), 64..512),
        chunk_sz in 32usize..128,
    ) {
        let sess = negotiate_session(WireProfile::Server, sender, recipient, nonce);
        let frames = chunk_payload(&sess, sender, Some(recipient), 7, 1, 5_000, &data, chunk_sz).unwrap();
        prop_assert!(!frames.is_empty());

        // Reassemble chunks in reverse order
        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut completed = None;
        for f in frames.iter().rev() {
            if let Some(done) = reassembler.ingest_frame(f, 5_010).unwrap() {
                completed = Some(done);
            }
        }
        let done = completed.expect("stream reassembled");
        prop_assert_eq!(done.data.clone(), data);
        prop_assert_eq!(done.blake3_digest, *blake3::hash(&done.data).as_bytes());
        prop_assert_eq!(reassembler.active_streams(), 0);

        // FlowController enforces credit window and pause
        let mut fc = FlowController::new(7, 100, 1_000).unwrap();
        prop_assert!(fc.try_consume(60).is_ok());
        prop_assert!(matches!(fc.try_consume(50), Err(ServerProfileError::WindowExhausted { .. })), "expected WindowExhausted");
        fc.apply_credit(&BackpressureCredit { stream_id: 7, grant_bytes: 0, pause: true }).unwrap();
        prop_assert!(matches!(fc.try_consume(1), Err(ServerProfileError::Paused { .. })), "expected Paused");

        // BulkSyncSession refuses delta before snapshot and enforces contiguous sequences
        let mut bulk = BulkSyncSession::new(64);
        prop_assert!(matches!(bulk.apply_delta(1, 0, 1), Err(ServerProfileError::BulkSync(_))));
        bulk.apply_snapshot(1, 10).unwrap();
        bulk.apply_delta(1, 10, 15).unwrap();
        prop_assert!(matches!(bulk.apply_delta(1, 14, 16), Err(ServerProfileError::BulkSync(_))));

        // GpuWorkCommit signing, verification, and monotonic ledger admission
        let worker_sk = SigningKey::from_bytes(&worker_seed);
        let c1 = sign_gpu_commit(&worker_sk, 1, job_digest, output_digest, 1, 1, 5_100).unwrap();
        prop_assert!(verify_gpu_commit(&c1).is_ok());

        let mut ledger = GpuCommitLedger::new();
        ledger.admit(&c1).unwrap();
        // Replaying same result_seq is refused
        prop_assert!(matches!(ledger.admit(&c1), Err(ServerProfileError::GpuCommit(_))));
    }
}
