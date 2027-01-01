//! Cross-module property-based tests for the `id-sync` wire profile negotiation,
//! `thin` postcard codec, and `rich` replica/cadence/asset pipeline
//! (`thin_codec`, `rich_profile`, and `profile_negotiation`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    InterestScope, NegotiatedSession, NegotiationConfig, ProfileSession, QosTier, SessionRole,
    SyncState, WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES,
    RICH_MAX_HZ, RICH_MIN_HZ, RichMessage, RichProfileError, RichReplicaEnvelope,
    decode_rich_frame, encode_rich_frame,
};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinCodecError, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

fn negotiate_pair(
    client_profile: WireProfile,
    nonce: [u8; 16],
) -> (NegotiatedSession, NegotiatedSession) {
    let mut initiator = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(client_profile),
        false,
    )
    .expect("initiator session");
    let mut responder = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .expect("responder session");

    let client_key = [1u8; 32];
    let server_key = [2u8; 32];
    let hello = initiator
        .start_hello(client_key, Some(server_key), 1_000, nonce)
        .expect("start_hello");
    let (server_active, accept_frame) = responder
        .accept_hello_frame(&hello, server_key, Some(client_key), 1_001)
        .expect("accept_hello_frame");
    let client_active = initiator
        .handle_response_frame(&accept_frame)
        .expect("handle_response_frame");
    (client_active, server_active)
}

fn arb_thin_qos() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
    ]
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn arb_room_id() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_thin_codec_roundtrip_and_bulk_backfill_rejection(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in arb_room_id(),
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
    ) {
        let msg = ThinMessage::JournalHead {
            room_id: room_id.clone(),
            epoch,
            head_seq,
            sync_state: sync_state.wire(),
        };
        let wire = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, &msg)
            .expect("encode thin frame");
        prop_assert!(wire.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded_msg) = decode_thin_frame(&wire).expect("decode thin frame");
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(meta.interest, Some(InterestScope::SingleRoom(room_id)));
        prop_assert_eq!(&decoded_msg, &msg);

        // Thin profile always forbids BulkBackfill QoS.
        let bulk_err = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            sync_state,
            &decoded_msg,
        );
        prop_assert!(matches!(bulk_err, Err(ThinCodecError::Invalid(_))));

        // Appending trailing garbage or exceeding THIN_MAX_FRAME_BYTES is rejected.
        let mut trailing = wire.clone();
        trailing.push(0xAA);
        prop_assert!(decode_thin_frame(&trailing).is_err());

        let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + 1];
        prop_assert_eq!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES + 1))
        );
    }

    #[test]
    fn prop_profile_session_handshake_and_rich_replica_roundtrip(
        nonce in any::<[u8; 16]>(),
        sender in any::<[u8; 32]>(),
        room_id in arb_room_id(),
        epoch in 1u64..=1_000u64,
        head_seq in 1u64..=10_000u64,
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1u16..=120u16,
        max_extrapolation_ms in 0u16..=MAX_EXTRAPOLATION_MS,
        jitter_buffer_frames in 1u8..=MAX_JITTER_BUFFER_FRAMES,
        entity_count in 0u32..=500u32,
        payload in prop::collection::vec(any::<u8>(), 0..=256),
        sync_state in arb_sync_state(),
    ) {
        let (client_sess, server_sess) = negotiate_pair(WireProfile::Rich, nonce);
        prop_assert_eq!(client_sess.profile(), WireProfile::Rich);
        prop_assert_eq!(server_sess.profile(), WireProfile::Rich);

        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        prop_assert!(cadence.validate().is_ok());
        prop_assert!(cadence.frame_interval_ms() > 0.0);

        let env = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            0,
            head_seq,
            true,
            sync_state,
            cadence,
            entity_count,
            payload.clone(),
        )
        .expect("valid rich replica envelope");
        prop_assert_eq!(env.payload_blake3, *blake3::hash(&payload).as_bytes());

        let msg = RichMessage::Replica(env.clone());
        let wire = encode_rich_frame(
            &client_sess,
            sender,
            None,
            7,
            head_seq,
            1_763_500_000_000,
            QosTier::StateReliable,
            sync_state,
            Some(InterestScope::SingleRoom(room_id.clone())),
            &msg,
        )
        .expect("encode rich frame");

        let (frame, meta, decoded) =
            decode_rich_frame(&server_sess, &wire).expect("decode rich frame");
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(meta.profile, WireProfile::Rich);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(decoded, RichMessage::Replica(env));
    }

    #[test]
    fn prop_rich_profile_rejects_thin_session_bad_cadence_and_bad_asset_urls(
        nonce in any::<[u8; 16]>(),
        bad_hz in prop_oneof![0u16..RICH_MIN_HZ, (RICH_MAX_HZ + 1)..=240u16],
        asset_id in arb_room_id(),
        digest in any::<[u8; 32]>(),
    ) {
        let bad_cadence = InterpolationCadence {
            target_hz: bad_hz,
            tick_rate_hz: 60,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 2,
        };
        prop_assert!(matches!(
            bad_cadence.validate(),
            Err(RichProfileError::InvalidCadence(_))
        ));

        // HTTP (non-HTTPS) and userinfo URLs are rejected on AssetDescriptor.
        let http_asset = AssetDescriptor {
            asset_id: asset_id.clone(),
            blake3_digest: digest,
            url: "http://cdn.example.com/asset.bin".to_owned(),
            byte_len: 1024,
            content_type: "application/octet-stream".to_owned(),
            immutable: true,
        };
        prop_assert!(matches!(
            http_asset.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let userinfo_asset = AssetDescriptor {
            asset_id: asset_id.clone(),
            blake3_digest: digest,
            url: "https://user:pass@cdn.example.com/asset.bin".to_owned(),
            byte_len: 1024,
            content_type: "application/octet-stream".to_owned(),
            immutable: true,
        };
        prop_assert!(matches!(
            userinfo_asset.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        // Valid HTTPS asset succeeds validation, but a Thin session cannot encode it.
        let valid_asset = AssetDescriptor {
            asset_id,
            blake3_digest: digest,
            url: "https://cdn.example.com/asset.bin".to_owned(),
            byte_len: 1024,
            content_type: "application/octet-stream".to_owned(),
            immutable: true,
        };
        prop_assert!(valid_asset.validate().is_ok());

        let (thin_client, _) = negotiate_pair(WireProfile::Thin, nonce);
        prop_assert_eq!(thin_client.profile(), WireProfile::Thin);
        let err = encode_rich_frame(
            &thin_client,
            [3u8; 32],
            None,
            1,
            1,
            1_000,
            QosTier::StateReliable,
            SyncState::Live,
            None,
            &RichMessage::Asset(valid_asset),
        );
        prop_assert_eq!(err, Err(RichProfileError::ProfileDisallowed(WireProfile::Thin)));
    }
}
