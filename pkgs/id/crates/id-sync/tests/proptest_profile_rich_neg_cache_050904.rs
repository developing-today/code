#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `profile_negotiation`, `rich_profile`, and `negative_cache`.
//! Refs #4406, #20785.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::profile_negotiation::{
    InterestScope, NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState, WireProfile,
};
use id_sync::rich_profile::{
    InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES, PrefetchHint,
    RICH_MAX_HZ, RICH_MIN_HZ, RichMessage, RichProfileError, RichReplicaEnvelope,
    decode_rich_frame, encode_rich_frame,
};
use proptest::prelude::*;

fn arb_profile() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Standard),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
    ]
}

fn arb_qos() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
        Just(QosTier::BulkBackfill),
    ]
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn negotiate_pair(
    client_profile: WireProfile,
    nonce: [u8; 16],
) -> (
    id_sync::profile_negotiation::NegotiatedSession,
    id_sync::profile_negotiation::NegotiatedSession,
) {
    let client_cfg = NegotiationConfig::for_profile(client_profile);
    let server_cfg = NegotiationConfig::server_all_profiles();
    let mut client = ProfileSession::new(SessionRole::Initiator, client_cfg, false).unwrap();
    let mut server = ProfileSession::new(SessionRole::Responder, server_cfg, false).unwrap();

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

proptest! {
    #[test]
    fn wire_enum_roundtrips_and_out_of_range_rejection(raw in any::<u8>()) {
        for p in [WireProfile::Thin, WireProfile::Standard, WireProfile::Rich, WireProfile::Server] {
            prop_assert_eq!(WireProfile::from_wire(p.wire()), Some(p));
        }
        for q in [
            QosTier::ControlCritical,
            QosTier::StateReliable,
            QosTier::PresenceBestEffort,
            QosTier::BulkBackfill,
        ] {
            prop_assert_eq!(QosTier::from_wire(q.wire()), Some(q));
        }
        for s in [SyncState::Live, SyncState::Stale, SyncState::OfflineAuthored] {
            prop_assert_eq!(SyncState::from_wire(s.wire()), Some(s));
        }
        if raw > 3 {
            prop_assert!(WireProfile::from_wire(raw).is_none());
            prop_assert!(QosTier::from_wire(raw).is_none());
        }
        if raw > 2 {
            prop_assert!(SyncState::from_wire(raw).is_none());
        }
    }

    #[test]
    fn profile_limits_are_monotone_and_handshake_converges(
        profile in arb_profile(),
        nonce in any::<[u8; 16]>(),
    ) {
        let ordered = [
            WireProfile::Thin,
            WireProfile::Standard,
            WireProfile::Rich,
            WireProfile::Server,
        ];
        for pair in ordered.windows(2) {
            prop_assert!(pair[0].limits().max_frame_bytes < pair[1].limits().max_frame_bytes);
            prop_assert!(pair[0].limits().max_rooms < pair[1].limits().max_rooms);
        }

        let (client_sess, server_sess) = negotiate_pair(profile, nonce);
        prop_assert_eq!(&client_sess, &server_sess);
        prop_assert_eq!(client_sess.profile(), profile);
        prop_assert_eq!(client_sess.nonce(), nonce);
        prop_assert_eq!(
            client_sess.capabilities() & !profile.capabilities_mask(),
            0
        );
    }

    #[test]
    fn rich_replica_frame_roundtrip_and_tamper_detection(
        nonce in any::<[u8; 16]>(),
        epoch in any::<u64>(),
        base_seq in 0u64..10_000,
        delta in 0u64..10_000,
        is_snapshot in any::<bool>(),
        qos in arb_qos(),
        sync_state in arb_sync_state(),
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1u16..=240,
        max_extrapolation_ms in 0u16..=MAX_EXTRAPOLATION_MS,
        jitter_buffer_frames in 1u8..=MAX_JITTER_BUFFER_FRAMES,
        entity_count in any::<u32>(),
        payload in proptest::collection::vec(any::<u8>(), 1..256),
    ) {
        let (rich_client, rich_server) = negotiate_pair(WireProfile::Rich, nonce);
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        prop_assert!(cadence.validate().is_ok());

        let head_seq = base_seq + delta;
        let env = RichReplicaEnvelope::new(
            "room-alpha".to_owned(),
            epoch,
            base_seq,
            head_seq,
            is_snapshot,
            sync_state,
            cadence,
            entity_count,
            payload.clone(),
        )
        .unwrap();

        let msg = RichMessage::Replica(env.clone());
        let encoded = encode_rich_frame(
            &rich_client,
            [1u8; 32],
            Some([2u8; 32]),
            7,
            42,
            2_000,
            qos,
            sync_state,
            Some(InterestScope::SingleRoom("room-alpha".to_owned())),
            &msg,
        )
        .unwrap();

        let (_frame, meta, decoded) = decode_rich_frame(&rich_server, &encoded).unwrap();
        prop_assert_eq!(meta.profile, WireProfile::Rich);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(decoded, msg);

        // Mutating payload without updating BLAKE3 must fail validation.
        let mut tampered = env;
        tampered.payload[0] ^= 0xff;
        prop_assert!(matches!(
            tampered.validate(),
            Err(RichProfileError::InvalidReplica(_))
        ));

        // Standard profile must refuse rich frame encoding.
        let (std_client, _) = negotiate_pair(WireProfile::Standard, nonce);
        let refused = encode_rich_frame(
            &std_client,
            [1u8; 32],
            Some([2u8; 32]),
            7,
            42,
            2_000,
            qos,
            sync_state,
            None,
            &RichMessage::Prefetch(PrefetchHint {
                room_ids: vec!["room-1".to_owned()],
                cabinet_ids: vec![],
                priority: 1,
            }),
        );
        prop_assert_eq!(
            refused,
            Err(RichProfileError::ProfileDisallowed(WireProfile::Standard))
        );
    }

    #[test]
    fn negative_cache_ttl_boundary_and_budget_invariants(
        key in any::<[u8; 32]>(),
        t0 in 0u64..1_000_000,
        ttl in 1u64..10_000,
        offset_before in 0u64..10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();

        // Zero TTL never retains an entry.
        cache.insert(key, t0, 0);
        prop_assert!(!cache.contains(&key, t0));
        prop_assert_eq!(cache.payload_bytes(), 0);

        // Positive TTL is live strictly before t0 + ttl, expired at t0 + ttl.
        cache.insert(key, t0, ttl);
        let probe_before = t0 + (offset_before % ttl);
        prop_assert!(cache.contains(&key, probe_before));
        prop_assert!(cache.payload_bytes() > 0);
        prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);

        prop_assert!(!cache.contains(&key, t0 + ttl));
        prop_assert_eq!(cache.payload_bytes(), 0);
    }
}
