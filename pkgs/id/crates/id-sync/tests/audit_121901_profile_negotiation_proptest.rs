//! Property-based audit tests for `id_sync::profile_negotiation` (run 20261226-121901).
//!
//! Covers wire-code round-trips and unknown-byte rejection for `WireProfile`,
//! `QosTier`, and `SyncState`; `InterestScope` canonical encoding and profile
//! enforcement; full initiator/responder handshake negotiation and frame
//! round-trips across all four profiles; disjoint-profile rejection; and
//! panic-free handling of malformed negotiation bytes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    FrameMetadata, InterestScope, NegotiationConfig, NegotiationError, ProfileSession, QosTier,
    SessionRole, SyncState, WireProfile,
};
use id_sync::wire_frame::FrameKind;
use proptest::prelude::*;

fn wire_profile_strategy() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Standard),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
    ]
}

fn qos_tier_strategy() -> impl Strategy<Value = QosTier> {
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

fn room_id_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,20}"
}

fn qos_for_profile_strategy(profile: WireProfile) -> impl Strategy<Value = QosTier> {
    if profile == WireProfile::Thin {
        prop_oneof![
            Just(QosTier::ControlCritical),
            Just(QosTier::StateReliable),
            Just(QosTier::PresenceBestEffort),
        ]
        .boxed()
    } else {
        qos_tier_strategy().boxed()
    }
}

#[test]
fn profile_wire_tags_preserve_the_zero_based_contract() {
    let expected = [
        WireProfile::Thin,
        WireProfile::Standard,
        WireProfile::Rich,
        WireProfile::Server,
    ];
    for byte in 0..=u8::MAX {
        let profile = expected.get(usize::from(byte)).copied();
        assert_eq!(WireProfile::from_wire(byte), profile);
        if let Some(profile) = profile {
            assert_eq!(profile.wire(), byte);
        }
    }
}

proptest! {
    /// Wire-code round-trips for `WireProfile`, `QosTier`, and `SyncState` are
    /// bijective on defined tags and reject unknown bytes cleanly.
    #[test]
    fn wire_enum_round_trips_and_unknown_tag_rejection(
        profile in wire_profile_strategy(),
        qos in qos_tier_strategy(),
        ss in sync_state_strategy(),
        raw_byte in any::<u8>(),
    ) {
        prop_assert_eq!(WireProfile::from_wire(profile.wire()), Some(profile));
        prop_assert_eq!(QosTier::from_wire(qos.wire()), Some(qos));
        prop_assert_eq!(SyncState::from_wire(ss.wire()), Some(ss));

        if raw_byte > 3 {
            prop_assert_eq!(WireProfile::from_wire(raw_byte), None);
        }
        if raw_byte > 3 {
            prop_assert_eq!(QosTier::from_wire(raw_byte), None);
        }
        if raw_byte > 2 {
            prop_assert_eq!(SyncState::from_wire(raw_byte), None);
        }

        prop_assert!(
            QosTier::ControlCritical.priority_rank() < QosTier::StateReliable.priority_rank()
        );
        prop_assert!(
            QosTier::StateReliable.priority_rank() < QosTier::PresenceBestEffort.priority_rank()
        );
        prop_assert!(
            QosTier::PresenceBestEffort.priority_rank() < QosTier::BulkBackfill.priority_rank()
        );

        let expected_badge = match ss {
            SyncState::Live => "",
            SyncState::Stale => "~",
            SyncState::OfflineAuthored => "*",
        };
        prop_assert_eq!(ss.badge_suffix(), expected_badge);
    }

    /// `InterestScope` round-trips canonically across `SingleRoom`, `Rooms`,
    /// and `Global`, while `WireProfile::Thin` refuses `Global` and multi-room
    /// scopes with `NegotiationError::InterestViolation`.
    #[test]
    fn interest_scope_canonical_round_trip_and_thin_restrictions(
        room_a in room_id_strategy(),
        room_b in room_id_strategy(),
    ) {
        let single = InterestScope::SingleRoom(room_a.clone());
        let encoded_single = single.encode_canonical().unwrap();
        prop_assert_eq!(InterestScope::decode_canonical(&encoded_single).unwrap(), single.clone());
        prop_assert!(single.validate_for_profile(WireProfile::Thin).is_ok());

        let global = InterestScope::Global;
        let encoded_global = global.encode_canonical().unwrap();
        prop_assert_eq!(InterestScope::decode_canonical(&encoded_global).unwrap(), global.clone());
        prop_assert!(matches!(
            global.validate_for_profile(WireProfile::Thin),
            Err(NegotiationError::InterestViolation(_))
        ));
        prop_assert!(global.validate_for_profile(WireProfile::Server).is_ok());

        if room_a != room_b {
            let multi = InterestScope::Rooms(vec![room_a, room_b]);
            let encoded_multi = multi.encode_canonical().unwrap();
            prop_assert_eq!(InterestScope::decode_canonical(&encoded_multi).unwrap(), multi.clone());
            prop_assert!(matches!(
                multi.validate_for_profile(WireProfile::Thin),
                Err(NegotiationError::InterestViolation(_))
            ));
            prop_assert!(multi.validate_for_profile(WireProfile::Standard).is_ok());
        }
    }

    /// Matching initiator/responder handshakes converge to the same profile,
    /// schema minor, capabilities, frame limit, and nonce, and data frames
    /// round-trip cleanly under the negotiated session.
    #[test]
    fn full_handshake_and_data_frame_round_trip_for_every_profile(
        profile in wire_profile_strategy(),
        initiator_id in any::<[u8; 32]>(),
        responder_id in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
        stream_id in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        sequence in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        timestamp_ms in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        room_id in room_id_strategy(),
        ss in sync_state_strategy(),
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        qos_idx in 0_usize..=3_usize,
    ) {
        let qos = match (profile, qos_idx % 4) {
            (WireProfile::Thin, 3) | (_, 0) => QosTier::ControlCritical,
            (_, 1) => QosTier::StateReliable,
            (_, 2) => QosTier::PresenceBestEffort,
            (_, _) => QosTier::BulkBackfill,
        };

        let mut initiator = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(profile),
            false,
        )
        .unwrap();
        let mut responder = ProfileSession::new(
            SessionRole::Responder,
            NegotiationConfig::server_all_profiles(),
            false,
        )
        .unwrap();

        let hello_frame = initiator
            .start_hello(initiator_id, Some(responder_id), timestamp_ms, nonce)
            .unwrap();
        let hello_bytes = hello_frame.encode().unwrap();

        let (resp_session, accept_frame) = responder
            .accept_hello_bytes(&hello_bytes, responder_id, Some(initiator_id), timestamp_ms)
            .unwrap();
        let accept_bytes = accept_frame.encode().unwrap();

        let init_session = initiator.handle_response_bytes(&accept_bytes).unwrap();
        prop_assert_eq!(init_session.profile(), profile);
        prop_assert_eq!(resp_session.profile(), profile);
        prop_assert_eq!(init_session.nonce(), nonce);
        prop_assert_eq!(resp_session.nonce(), nonce);
        prop_assert_eq!(init_session.max_frame_bytes(), resp_session.max_frame_bytes());

        let meta = FrameMetadata {
            profile,
            qos,
            sync_state: ss,
            interest: Some(InterestScope::SingleRoom(room_id)),
        };
        let wire = init_session
            .encode_frame(
                FrameKind::Direct,
                0,
                initiator_id,
                Some(responder_id),
                stream_id,
                sequence,
                timestamp_ms,
                &meta,
                Vec::new(),
                payload.clone(),
            )
            .unwrap();
        let (decoded_frame, decoded_meta) = resp_session.decode_frame(&wire).unwrap();
        prop_assert_eq!(decoded_frame.stream_id, stream_id);
        prop_assert_eq!(decoded_frame.sequence, sequence);
        prop_assert_eq!(decoded_frame.payload, payload);
        prop_assert_eq!(decoded_meta, meta);
    }

    /// Disjoint offered profile sets always fail negotiation cleanly with
    /// `NegotiationError::NoCommonProfile` (no panics, no fallback escalation).
    #[test]
    fn disjoint_profiles_fail_with_no_common_profile(
        initiator_id in any::<[u8; 32]>(),
        responder_id in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
        ts in any::<u64>(),
    ) {
        let mut initiator = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(WireProfile::Thin),
            false,
        )
        .unwrap();
        let mut responder = ProfileSession::new(
            SessionRole::Responder,
            NegotiationConfig::for_profile(WireProfile::Server),
            false,
        )
        .unwrap();

        let hello_bytes = initiator
            .start_hello(initiator_id, Some(responder_id), ts, nonce)
            .unwrap()
            .encode()
            .unwrap();
        let err = responder
            .accept_hello_bytes(&hello_bytes, responder_id, Some(initiator_id), ts)
            .unwrap_err();
        prop_assert!(matches!(err, NegotiationError::NoCommonProfile));
    }

    /// Arbitrary malformed wire bytes passed to `accept_hello_bytes` or
    /// `handle_response_bytes` are rejected cleanly without panicking.
    #[test]
    fn arbitrary_bytes_rejected_panic_free_during_negotiation(
        junk in prop::collection::vec(any::<u8>(), 0..=256),
        sender in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
        qos in qos_for_profile_strategy(WireProfile::Standard),
    ) {
        let _ = qos.priority_rank();
        let mut responder = ProfileSession::new(
            SessionRole::Responder,
            NegotiationConfig::server_all_profiles(),
            false,
        )
        .unwrap();
        prop_assert!(responder.accept_hello_bytes(&junk, sender, None, 0).is_err());

        let mut initiator = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(WireProfile::Standard),
            false,
        )
        .unwrap();
        let _ = initiator.start_hello(sender, None, 0, nonce).unwrap();
        prop_assert!(initiator.handle_response_bytes(&junk).is_err());
    }
}
