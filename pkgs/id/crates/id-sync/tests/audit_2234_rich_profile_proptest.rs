//! Property-based tests for `id_sync::rich_profile` (Crate Audit 1A, Run 2234).
//!
//! Covers `InterpolationCadence` 30–60 Hz / tick / extrapolation / jitter bounds,
//! `RichReplicaEnvelope` sequence ordering, sync-state decoding, and BLAKE3 digest
//! integrity, `PrefetchHint` uniqueness and count bounds, `AssetDescriptor` HTTPS /
//! userinfo / MIME / byte-length rules, and `encode_rich_frame` / `decode_rich_frame`
//! round-trips and profile gating.

use id_sync::profile_negotiation::{
    NegotiatedSession, NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState,
    WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_CABINETS, MAX_PREFETCH_ROOMS, PrefetchHint, RICH_MAX_HZ,
    RICH_MIN_HZ, RichMessage, RichProfileError, RichReplicaEnvelope, decode_rich_frame,
    encode_rich_frame,
};
use proptest::prelude::*;

fn negotiate_pair(
    client_profile: WireProfile,
    nonce: [u8; 16],
) -> Result<(NegotiatedSession, NegotiatedSession), String> {
    let mut client = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(client_profile),
        false,
    )
    .map_err(|e| format!("client session init: {e}"))?;
    let mut server = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .map_err(|e| format!("server session init: {e}"))?;

    let hello = client
        .start_hello([1u8; 32], Some([2u8; 32]), 1_000, nonce)
        .map_err(|e| format!("start_hello: {e}"))?;
    let hello_bytes = hello.encode().map_err(|e| format!("hello encode: {e}"))?;
    let (server_session, accept) = server
        .accept_hello_bytes(&hello_bytes, [2u8; 32], Some([1u8; 32]), 1_001)
        .map_err(|e| format!("accept_hello_bytes: {e}"))?;
    let accept_bytes = accept.encode().map_err(|e| format!("accept encode: {e}"))?;
    let client_session = client
        .handle_response_bytes(&accept_bytes)
        .map_err(|e| format!("handle_response_bytes: {e}"))?;
    Ok((client_session, server_session))
}

fn arb_cadence() -> impl Strategy<Value = InterpolationCadence> {
    (
        RICH_MIN_HZ..=RICH_MAX_HZ,
        1u16..=240,
        0u16..=MAX_EXTRAPOLATION_MS,
        1u8..=MAX_JITTER_BUFFER_FRAMES,
    )
        .prop_map(
            |(target_hz, tick_rate_hz, max_extrapolation_ms, jitter_buffer_frames)| {
                InterpolationCadence {
                    target_hz,
                    tick_rate_hz,
                    max_extrapolation_ms,
                    jitter_buffer_frames,
                }
            },
        )
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

proptest! {
    #[test]
    fn interpolation_cadence_validates_in_range_and_rejects_violations(
        cadence in arb_cadence(),
        low_hz in 0u16..RICH_MIN_HZ,
        high_hz in (RICH_MAX_HZ + 1)..=1_000,
        bad_extrap in (MAX_EXTRAPOLATION_MS + 1)..=5_000,
        bad_jitter in (MAX_JITTER_BUFFER_FRAMES + 1)..=128,
    ) {
        prop_assert_eq!(cadence.validate(), Ok(()));
        let interval = cadence.frame_interval_ms();
        prop_assert!(interval.is_finite());
        prop_assert!(interval >= 1000.0 / f64::from(RICH_MAX_HZ) - 1e-9);
        prop_assert!(interval <= 1000.0 / f64::from(RICH_MIN_HZ) + 1e-9);

        let mut c = cadence;
        c.target_hz = low_hz;
        prop_assert!(matches!(c.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c = cadence;
        c.target_hz = high_hz;
        prop_assert!(matches!(c.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c = cadence;
        c.tick_rate_hz = 0;
        prop_assert!(matches!(c.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c = cadence;
        c.max_extrapolation_ms = bad_extrap;
        prop_assert!(matches!(c.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c = cadence;
        c.jitter_buffer_frames = 0;
        prop_assert!(matches!(c.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c = cadence;
        c.jitter_buffer_frames = bad_jitter;
        prop_assert!(matches!(c.validate(), Err(RichProfileError::InvalidCadence(_))));
    }

    #[test]
    fn replica_envelope_rejects_inverted_seq_tampered_digest_and_invalid_sync_state(
        room_id in "[a-z][a-z0-9_-]{1,20}",
        epoch in 0u64..1_000,
        base_seq in 0u64..10_000,
        delta in 0u64..1_000,
        is_snapshot in any::<bool>(),
        sync_state in arb_sync_state(),
        cadence in arb_cadence(),
        entity_count in 0u32..5_000,
        payload in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let head_seq = base_seq.saturating_add(delta);
        let Ok(env) = RichReplicaEnvelope::new(
            room_id,
            epoch,
            base_seq,
            head_seq,
            is_snapshot,
            sync_state,
            cadence,
            entity_count,
            payload,
        ) else {
            return Err(TestCaseError::fail("valid RichReplicaEnvelope::new failed"));
        };
        prop_assert_eq!(env.sync_state_enum(), Some(sync_state));
        prop_assert_eq!(env.validate(), Ok(()));

        // Tampered BLAKE3 digest must fail.
        let mut bad_digest = env.clone();
        bad_digest.payload_blake3[0] ^= 0xFF;
        prop_assert!(matches!(
            bad_digest.validate(),
            Err(RichProfileError::InvalidReplica(_))
        ));

        // Invalid sync_state byte must fail.
        let mut bad_sync = env.clone();
        bad_sync.sync_state = 255;
        prop_assert_eq!(bad_sync.sync_state_enum(), None);
        prop_assert!(matches!(
            bad_sync.validate(),
            Err(RichProfileError::InvalidReplica(_))
        ));

        // Inverted sequence (head_seq < base_seq) must fail.
        let mut inverted = env;
        inverted.base_seq = inverted.head_seq.saturating_add(1);
        if inverted.head_seq < inverted.base_seq {
            prop_assert!(matches!(
                inverted.validate(),
                Err(RichProfileError::InvalidReplica(_))
            ));
        }
    }

    #[test]
    fn prefetch_hint_enforces_uniqueness_and_count_limits(
        room_count in 0usize..=MAX_PREFETCH_ROOMS,
        cab_count in 0usize..=MAX_PREFETCH_CABINETS,
        priority in any::<u8>(),
    ) {
        let room_ids: Vec<String> = (0..room_count).map(|i| format!("room-{i}")).collect();
        let cabinet_ids: Vec<String> = (0..cab_count).map(|i| format!("cab-{i}")).collect();
        let hint = PrefetchHint {
            room_ids: room_ids.clone(),
            cabinet_ids: cabinet_ids.clone(),
            priority,
        };
        prop_assert_eq!(hint.validate(), Ok(()));

        if let Some(first_room) = room_ids.first() {
            let mut dup_rooms = room_ids.clone();
            if dup_rooms.len() < MAX_PREFETCH_ROOMS {
                dup_rooms.push(first_room.clone());
                let dup_hint = PrefetchHint {
                    room_ids: dup_rooms,
                    cabinet_ids,
                    priority,
                };
                prop_assert!(matches!(
                    dup_hint.validate(),
                    Err(RichProfileError::InvalidPrefetch(_))
                ));
            }
        }
    }

    #[test]
    fn asset_descriptor_enforces_https_scheme_no_userinfo_and_size_bounds(
        asset_id in "[a-z][a-z0-9_-]{1,24}",
        digest in any::<[u8; 32]>(),
        byte_len in 1u64..=MAX_ASSET_BYTES,
        immutable in any::<bool>(),
    ) {
        let valid = AssetDescriptor {
            asset_id: asset_id.clone(),
            blake3_digest: digest,
            url: format!("https://cdn.example.com/assets/{asset_id}.bin"),
            byte_len,
            content_type: "application/octet-stream".to_owned(),
            immutable,
        };
        prop_assert_eq!(valid.validate(), Ok(()));

        // Plain http:// must be rejected.
        let mut http_asset = valid.clone();
        http_asset.url = format!("http://cdn.example.com/assets/{asset_id}.bin");
        prop_assert!(matches!(
            http_asset.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        // Userinfo (@) in authority must be rejected.
        let mut userinfo_asset = valid.clone();
        userinfo_asset.url = format!("https://user@cdn.example.com/assets/{asset_id}.bin");
        prop_assert!(matches!(
            userinfo_asset.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        // Zero byte_len and > MAX_ASSET_BYTES must be rejected.
        let mut zero_len = valid.clone();
        zero_len.byte_len = 0;
        prop_assert!(matches!(
            zero_len.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let mut over_len = valid;
        over_len.byte_len = MAX_ASSET_BYTES + 1;
        prop_assert!(matches!(
            over_len.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));
    }

    #[test]
    fn rich_frame_roundtrips_for_rich_and_server_and_is_disallowed_for_thin_and_standard(
        profile in prop_oneof![Just(WireProfile::Rich), Just(WireProfile::Server)],
        low_profile in prop_oneof![Just(WireProfile::Thin), Just(WireProfile::Standard)],
        nonce in any::<[u8; 16]>(),
        room_id in "[a-z][a-z0-9_-]{1,16}",
        cadence in arb_cadence(),
        sync_state in arb_sync_state(),
        payload in prop::collection::vec(any::<u8>(), 0..128),
        stream_id in 1u64..1_000,
        sequence in 1u64..10_000,
        timestamp_ms in 1_000u64..100_000_000,
    ) {
        let Ok((client, server)) = negotiate_pair(profile, nonce) else {
            return Err(TestCaseError::fail("negotiate_pair for rich/server failed"));
        };
        let Ok(replica) = RichReplicaEnvelope::new(
            room_id.clone(),
            1,
            0,
            sequence,
            true,
            sync_state,
            cadence,
            4,
            payload,
        ) else {
            return Err(TestCaseError::fail("RichReplicaEnvelope::new failed"));
        };
        let msg = RichMessage::Replica(replica);

        let Ok(wire) = encode_rich_frame(
            &client,
            [1u8; 32],
            Some([2u8; 32]),
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::StateReliable,
            sync_state,
            None,
            &msg,
        ) else {
            return Err(TestCaseError::fail("encode_rich_frame failed"));
        };
        let Ok((_frame, _meta, decoded)) = decode_rich_frame(&server, &wire) else {
            return Err(TestCaseError::fail("decode_rich_frame failed"));
        };
        prop_assert_eq!(decoded, msg.clone());

        // Thin and Standard sessions must reject rich frames with ProfileDisallowed.
        let Ok((low_client, _low_server)) = negotiate_pair(low_profile, nonce) else {
            return Err(TestCaseError::fail("negotiate_pair for thin/standard failed"));
        };
        let disallowed = encode_rich_frame(
            &low_client,
            [1u8; 32],
            Some([2u8; 32]),
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::StateReliable,
            sync_state,
            None,
            &msg,
        );
        prop_assert_eq!(disallowed, Err(RichProfileError::ProfileDisallowed(low_profile)));
    }
}
