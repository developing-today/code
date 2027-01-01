//! Property-based tests for `id_sync::profile_negotiation` (`WireProfile`,
//! `QosTier`, `SyncState`, `validate_room_id`, `InterestScope`, and
//! `ProfileSession` handshake negotiation).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::profile_negotiation::{
    CAP_KNOWN_MASK, FrameMetadata, InterestScope, MAX_ROOM_ID_LEN, NegotiationConfig,
    NegotiationError, ProfileSession, QosTier, SessionRole, SyncState, WireProfile,
    validate_room_id,
};
use id_sync::wire_frame::FrameKind;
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

fn arb_room_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,32}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn wire_enum_roundtrips_and_rejects_unknown_bytes(
        profile in arb_profile(),
        qos in arb_qos(),
        sync in arb_sync_state(),
        unknown in 4u8..=u8::MAX,
    ) {
        prop_assert_eq!(WireProfile::from_wire(profile.wire()), Some(profile));
        prop_assert_eq!(QosTier::from_wire(qos.wire()), Some(qos));
        prop_assert_eq!(SyncState::from_wire(sync.wire()), Some(sync));

        prop_assert_eq!(WireProfile::from_wire(unknown), None);
        prop_assert_eq!(QosTier::from_wire(unknown), None);
        prop_assert_eq!(SyncState::from_wire(unknown), None);
        prop_assert_eq!(profile.capabilities_mask() & !CAP_KNOWN_MASK, 0);
    }

    #[test]
    fn validate_room_id_accepts_safe_ids_and_rejects_empty_or_oversized(
        room in arb_room_id(),
        extra in (MAX_ROOM_ID_LEN + 1)..=(MAX_ROOM_ID_LEN + 32),
    ) {
        prop_assert!(validate_room_id(&room).is_ok());
        prop_assert!(validate_room_id("").is_err());
        prop_assert!(validate_room_id(&"a".repeat(extra)).is_err());
        prop_assert!(validate_room_id("bad room").is_err());
    }

    #[test]
    fn interest_scope_canonical_roundtrip_and_trailing_rejection(
        room in arb_room_id(),
        rooms in prop::collection::vec(arb_room_id(), 1..=4),
        extra in any::<u8>(),
    ) {
        let mut unique_rooms = rooms;
        unique_rooms.sort();
        unique_rooms.dedup();

        for scope in [
            InterestScope::SingleRoom(room),
            InterestScope::Rooms(unique_rooms),
            InterestScope::Global,
        ] {
            let encoded = scope
                .encode_canonical()
                .map_err(|err| TestCaseError::fail(format!("encode scope failed: {err}")))?;
            let decoded = InterestScope::decode_canonical(&encoded)
                .map_err(|err| TestCaseError::fail(format!("decode scope failed: {err}")))?;
            prop_assert_eq!(&decoded, &scope);

            let mut trailing = encoded;
            trailing.push(extra);
            prop_assert!(InterestScope::decode_canonical(&trailing).is_err());
        }
    }

    #[test]
    fn profile_session_handshake_and_frame_roundtrip(
        profile in arb_profile(),
        qos in arb_qos(),
        sync_state in arb_sync_state(),
        sender in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let mut initiator = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(profile),
            false,
        )
        .map_err(|err| TestCaseError::fail(format!("initiator init failed: {err}")))?;
        let mut responder = ProfileSession::new(
            SessionRole::Responder,
            NegotiationConfig::server_all_profiles(),
            false,
        )
        .map_err(|err| TestCaseError::fail(format!("responder init failed: {err}")))?;

        let hello = initiator
            .start_hello(sender, None, timestamp_ms, nonce)
            .map_err(|err| TestCaseError::fail(format!("start_hello failed: {err}")))?;
        let (server_session, accept) = responder
            .accept_hello_frame(&hello, [2u8; 32], None, timestamp_ms.saturating_add(1))
            .map_err(|err| TestCaseError::fail(format!("accept_hello failed: {err}")))?;
        let client_session = initiator
            .handle_response_frame(&accept)
            .map_err(|err| TestCaseError::fail(format!("handle_response failed: {err}")))?;

        prop_assert_eq!(client_session.profile(), profile);
        prop_assert_eq!(server_session.profile(), profile);
        prop_assert_eq!(client_session.capabilities(), server_session.capabilities());
        prop_assert_eq!(client_session.max_frame_bytes(), server_session.max_frame_bytes());

        // Thin frames must carry a SingleRoom interest scope and may
        // not use BulkBackfill QoS; every other profile accepts the
        // generated QoS with no interest scope.
        let effective_qos = if profile == WireProfile::Thin && qos == QosTier::BulkBackfill {
            QosTier::StateReliable
        } else {
            qos
        };
        let interest = if profile == WireProfile::Thin {
            Some(InterestScope::SingleRoom("room-1".to_owned()))
        } else {
            None
        };
        let meta = FrameMetadata {
            profile,
            qos: effective_qos,
            sync_state,
            interest: interest.clone(),
        };
        let wire = client_session
            .encode_frame(
                FrameKind::Direct,
                0,
                sender,
                None,
                stream_id,
                sequence,
                timestamp_ms,
                &meta,
                Vec::new(),
                payload.clone(),
            )
            .map_err(|err| TestCaseError::fail(format!("encode_frame failed: {err}")))?;

        let (frame, decoded_meta) = server_session
            .decode_frame(&wire)
            .map_err(|err| TestCaseError::fail(format!("decode_frame failed: {err}")))?;
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.payload, payload);
        prop_assert_eq!(decoded_meta.profile, profile);
        prop_assert_eq!(decoded_meta.qos, effective_qos);
        prop_assert_eq!(decoded_meta.interest, interest);
        prop_assert_eq!(decoded_meta.sync_state, sync_state);
    }

    #[test]
    fn handshake_enforces_downgrade_floor_rejection(
        nonce in any::<[u8; 16]>(),
    ) {
        let mut thin_client = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(WireProfile::Thin),
            false,
        )
        .map_err(|err| TestCaseError::fail(format!("thin init failed: {err}")))?;
        let mut rich_only_server_cfg = NegotiationConfig::for_profile(WireProfile::Rich);
        rich_only_server_cfg.required_min_profile = WireProfile::Rich;
        let mut rich_server = ProfileSession::new(
            SessionRole::Responder,
            rich_only_server_cfg,
            false,
        )
        .map_err(|err| TestCaseError::fail(format!("rich init failed: {err}")))?;

        let hello = thin_client
            .start_hello([1u8; 32], None, 1_000, nonce)
            .map_err(|err| TestCaseError::fail(format!("hello failed: {err}")))?;

        // Rich-only offered set: no profile is common to both peers,
        // which is reported before any downgrade-floor check.
        let res = rich_server.accept_hello_frame(&hello, [2u8; 32], None, 1_001);
        prop_assert!(matches!(res, Err(NegotiationError::NoCommonProfile)));

        // Thin is common but below the responder's Rich floor: the
        // downgrade refusal proper.
        let mut floored_cfg = NegotiationConfig::for_profile(WireProfile::Rich);
        floored_cfg.offered_profiles = vec![WireProfile::Thin, WireProfile::Rich];
        floored_cfg.required_min_profile = WireProfile::Rich;
        let mut floored_server = ProfileSession::new(SessionRole::Responder, floored_cfg, false)
            .map_err(|err| TestCaseError::fail(format!("floored init failed: {err}")))?;
        let floored_res = floored_server.accept_hello_frame(&hello, [2u8; 32], None, 1_002);
        prop_assert!(matches!(
            floored_res,
            Err(NegotiationError::DowngradeRefused(_))
        ));
    }
}
