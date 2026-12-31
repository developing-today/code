//! Regression tests for `id_sync::profile_negotiation` (`Refs #27689`).
//!
//! Covers wire-profile/QoS/sync-state tags, canonical `InterestScope` bounds,
//! fail-closed `ProfileSession` handshakes, downgrade/escalation guards,
//! Thin-profile TLV and flag restrictions, and legacy v1 admission rules.

use id_sync::profile_negotiation::{
    CAP_FULL_REPLICA, CAP_KNOWN_MASK, CAP_QOS_METADATA, CAP_SYNC_STATE, EXT_CHUNK_META,
    EXT_QOS_TIER, EXT_SYNC_STATE, EXT_WIRE_PROFILE, FrameMetadata, InterestScope, MAX_ROOM_ID_LEN, NegotiationConfig,
    NegotiationError, ProfileSession, QosTier, ReceivedFrame, SessionRole, SessionState, SyncState,
    WireProfile, validate_room_id,
};
use id_sync::wire_frame::{ErrorCode, FLAG_FRAGMENTED, FrameKind, FrameV1, SCHEMA_MAJOR};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn sender_a() -> [u8; 32] {
    [0x11; 32]
}

fn sender_b() -> [u8; 32] {
    [0x22; 32]
}

#[test]
fn wire_profile_qos_and_sync_state_tags_roundtrip() {
    let profiles = [
        (WireProfile::Thin, 0_u8),
        (WireProfile::Standard, 1_u8),
        (WireProfile::Rich, 2_u8),
        (WireProfile::Server, 3_u8),
    ];
    let mut prev_max = 0_usize;
    for (profile, wire) in profiles {
        assert_eq!(profile.wire(), wire);
        assert_eq!(WireProfile::from_wire(wire), Some(profile));
        let limits = profile.limits();
        assert!(limits.max_frame_bytes >= prev_max);
        prev_max = limits.max_frame_bytes;
        assert_eq!(profile.capabilities_mask() & !CAP_KNOWN_MASK, 0);
    }
    assert_eq!(WireProfile::from_wire(4), None);

    let tiers = [
        (QosTier::ControlCritical, 0_u8),
        (QosTier::StateReliable, 1_u8),
        (QosTier::PresenceBestEffort, 2_u8),
        (QosTier::BulkBackfill, 3_u8),
    ];
    for (tier, wire) in tiers {
        assert_eq!(tier.wire(), wire);
        assert_eq!(QosTier::from_wire(wire), Some(tier));
        assert_eq!(tier.priority_rank(), wire);
    }
    assert_eq!(QosTier::from_wire(9), None);

    assert_eq!(SyncState::Live.wire(), 0);
    assert_eq!(SyncState::Stale.wire(), 1);
    assert_eq!(SyncState::OfflineAuthored.wire(), 2);
    assert_eq!(SyncState::Live.badge_suffix(), "");
    assert_eq!(SyncState::Stale.badge_suffix(), "~");
    assert_eq!(SyncState::OfflineAuthored.badge_suffix(), "*");
    assert_eq!(SyncState::from_wire(3), None);
}

#[test]
fn interest_scope_canonical_roundtrip_and_thin_bounds() -> TestResult {
    validate_room_id("room-alpha")?;
    assert!(validate_room_id("").is_err());
    let too_long = "r".repeat(MAX_ROOM_ID_LEN + 1);
    assert!(validate_room_id(&too_long).is_err());

    let single = InterestScope::SingleRoom("lobby".to_owned());
    single.validate_for_profile(WireProfile::Thin)?;
    let encoded_single = single.encode_canonical()?;
    assert_eq!(InterestScope::decode_canonical(&encoded_single)?, single);

    let mut trailing = encoded_single.clone();
    trailing.push(0x00);
    assert!(matches!(
        InterestScope::decode_canonical(&trailing),
        Err(NegotiationError::TrailingBytes(_))
    ));

    let rooms = InterestScope::Rooms(vec!["alpha".to_owned(), "beta".to_owned()]);
    assert!(matches!(
        rooms.validate_for_profile(WireProfile::Thin),
        Err(NegotiationError::InterestViolation(_))
    ));
    rooms.validate_for_profile(WireProfile::Standard)?;
    let encoded_rooms = rooms.encode_canonical()?;
    assert_eq!(InterestScope::decode_canonical(&encoded_rooms)?, rooms);

    let global = InterestScope::Global;
    assert!(matches!(
        global.validate_for_profile(WireProfile::Thin),
        Err(NegotiationError::InterestViolation(_))
    ));
    global.validate_for_profile(WireProfile::Server)?;
    let encoded_global = global.encode_canonical()?;
    assert_eq!(InterestScope::decode_canonical(&encoded_global)?, global);
    Ok(())
}

#[test]
fn rich_handshake_negotiates_and_roundtrips_direct_frame() -> TestResult {
    let mut initiator = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Rich),
        false,
    )?;
    let mut responder = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )?;

    let nonce = [0x42; 16];
    let hello = initiator.start_hello(sender_a(), Some(sender_b()), 1_700_000_000_000, nonce)?;
    let hello_bytes = hello.encode()?;
    let (resp_session, accept_frame) = responder.accept_hello_bytes(
        &hello_bytes,
        sender_b(),
        Some(sender_a()),
        1_700_000_000_010,
    )?;
    let accept_bytes = accept_frame.encode()?;
    let init_session = initiator.handle_response_bytes(&accept_bytes)?;

    assert_eq!(init_session, resp_session);
    assert_eq!(init_session.profile(), WireProfile::Rich);
    assert_eq!(init_session.nonce(), nonce);
    assert!(init_session.has_capability(CAP_QOS_METADATA));
    assert!(init_session.has_capability(CAP_SYNC_STATE));
    assert!(init_session.has_capability(CAP_FULL_REPLICA));
    assert!(matches!(initiator.state(), SessionState::Active(_)));
    assert!(matches!(responder.state(), SessionState::Active(_)));

    let metadata = FrameMetadata {
        profile: WireProfile::Rich,
        qos: QosTier::StateReliable,
        sync_state: SyncState::Live,
        interest: Some(InterestScope::Rooms(vec!["room-1".to_owned()])),
    };
    let wire_bytes = init_session.encode_frame(
        FrameKind::Direct,
        0,
        sender_a(),
        Some(sender_b()),
        7,
        1,
        1_700_000_000_020,
        &metadata,
        Vec::new(),
        b"hello-rich".to_vec(),
    )?;

    match responder.receive_data_bytes(&wire_bytes)? {
        ReceivedFrame::Negotiated {
            frame,
            metadata: decoded_meta,
        } => {
            assert_eq!(frame.payload, b"hello-rich");
            assert_eq!(decoded_meta, metadata);
        }
        ReceivedFrame::LegacyStandard { .. } => {
            return Err("expected Negotiated frame after active handshake".into());
        }
    }
    Ok(())
}

#[test]
fn thin_profile_enforces_single_room_and_disallows_bulk_backfill_or_flags() -> TestResult {
    let mut initiator = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Thin),
        false,
    )?;
    let mut responder = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )?;

    let hello = initiator.start_hello(sender_a(), None, 100, [0x09; 16])?;
    let (resp_session, accept) = responder.accept_hello_frame(&hello, sender_b(), None, 101)?;
    let init_session = initiator.handle_response_frame(&accept)?;
    assert_eq!(init_session.profile(), WireProfile::Thin);
    assert_eq!(resp_session.profile(), WireProfile::Thin);

    let ok_meta = FrameMetadata {
        profile: WireProfile::Thin,
        qos: QosTier::ControlCritical,
        sync_state: SyncState::OfflineAuthored,
        interest: Some(InterestScope::SingleRoom("thin-room".to_owned())),
    };
    let ok_bytes = init_session.encode_frame(
        FrameKind::Direct,
        0,
        sender_a(),
        None,
        1,
        1,
        102,
        &ok_meta,
        Vec::new(),
        b"ok".to_vec(),
    )?;
    assert!(matches!(
        responder.receive_data_bytes(&ok_bytes)?,
        ReceivedFrame::Negotiated { .. }
    ));

    let bulk_meta = FrameMetadata {
        profile: WireProfile::Thin,
        qos: QosTier::BulkBackfill,
        sync_state: SyncState::Live,
        interest: Some(InterestScope::SingleRoom("thin-room".to_owned())),
    };
    let bulk_err = init_session.encode_frame(
        FrameKind::Direct,
        0,
        sender_a(),
        None,
        1,
        2,
        103,
        &bulk_meta,
        Vec::new(),
        b"nope".to_vec(),
    );
    assert!(matches!(
        bulk_err,
        Err(NegotiationError::FeatureDisallowed {
            profile: WireProfile::Thin,
            feature: "bulk_backfill_qos",
        })
    ));

    let missing_interest = FrameMetadata {
        profile: WireProfile::Thin,
        qos: QosTier::StateReliable,
        sync_state: SyncState::Live,
        interest: None,
    };
    let interest_err = init_session.encode_frame(
        FrameKind::Direct,
        0,
        sender_a(),
        None,
        1,
        3,
        104,
        &missing_interest,
        Vec::new(),
        b"nope".to_vec(),
    );
    assert!(matches!(
        interest_err,
        Err(NegotiationError::InterestViolation(_))
    ));

    let frag_err = init_session.encode_frame(
        FrameKind::Direct,
        FLAG_FRAGMENTED,
        sender_a(),
        None,
        1,
        4,
        105,
        &ok_meta,
        Vec::new(),
        b"nope".to_vec(),
    );
    assert!(matches!(
        frag_err,
        Err(NegotiationError::FeatureDisallowed {
            profile: WireProfile::Thin,
            feature: "fragmentation",
        })
    ));
    Ok(())
}

#[test]
fn downgrade_refusal_transitions_session_to_rejected_and_builds_reject_frame() -> TestResult {
    let mut initiator = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Thin),
        false,
    )?;
    let mut responder_cfg = NegotiationConfig::server_all_profiles();
    responder_cfg.required_min_profile = WireProfile::Rich;
    let mut responder = ProfileSession::new(SessionRole::Responder, responder_cfg, false)?;

    let nonce = [0x77; 16];
    let hello = initiator.start_hello(sender_a(), Some(sender_b()), 500, nonce)?;
    let err = match responder.accept_hello_frame(&hello, sender_b(), Some(sender_a()), 501) {
        Ok(_) => return Err("expected responder to refuse Thin below Rich floor".into()),
        Err(err) => err,
    };
    assert!(matches!(err, NegotiationError::DowngradeRefused(_)));
    assert_eq!(err.error_code(), ErrorCode::NoCommonVersion);
    assert!(matches!(responder.state(), SessionState::Rejected(_)));
    assert!(responder.active().is_none());

    let reject_frame = ProfileSession::build_reject_frame(
        &err,
        nonce,
        sender_b(),
        Some(sender_a()),
        502,
    )?;
    let init_err = initiator.handle_response_frame(&reject_frame);
    assert!(matches!(
        init_err,
        Err(NegotiationError::RemoteRejected { code, .. })
            if code == ErrorCode::NoCommonVersion as u8
    ));
    assert!(matches!(initiator.state(), SessionState::Rejected(_)));
    Ok(())
}

#[test]
fn legacy_v1_admission_blocks_profile_tlvs_and_fragmentation() -> TestResult {
    let strict_session = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )?;
    let legacy_session = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        true,
    )?;

    let plain_v1 = FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender: sender_a(),
        recipient: Some(sender_b()),
        stream_id: 1,
        sequence: 1,
        timestamp_ms: 900,
        extensions: Vec::new(),
        payload: b"legacy-v1".to_vec(),
    };
    let plain_bytes = plain_v1.encode()?;
    assert!(matches!(
        strict_session.receive_data_bytes(&plain_bytes),
        Err(NegotiationError::NotNegotiated)
    ));
    assert!(matches!(
        legacy_session.receive_data_bytes(&plain_bytes)?,
        ReceivedFrame::LegacyStandard { frame } if frame.payload == b"legacy-v1"
    ));

    let mut with_profile_tlv = plain_v1.clone();
    // Complete profile metadata (a lone profile TLV is partial metadata and
    // fails earlier as InvalidMetadata in FrameMetadata::from_frame).
    with_profile_tlv
        .extensions
        .push((EXT_WIRE_PROFILE, vec![WireProfile::Server.wire()]));
    with_profile_tlv
        .extensions
        .push((EXT_QOS_TIER, vec![QosTier::StateReliable.wire()]));
    with_profile_tlv
        .extensions
        .push((EXT_SYNC_STATE, vec![SyncState::Live.wire()]));
    let escalated_bytes = with_profile_tlv.encode()?;
    assert!(matches!(
        legacy_session.receive_data_bytes(&escalated_bytes),
        Err(NegotiationError::NotNegotiated)
    ));

    let mut with_chunk_meta = plain_v1.clone();
    with_chunk_meta
        .extensions
        .push((EXT_CHUNK_META, vec![0x01]));
    let chunk_bytes = with_chunk_meta.encode()?;
    assert!(matches!(
        legacy_session.receive_data_bytes(&chunk_bytes),
        Err(NegotiationError::NotNegotiated)
    ));

    let mut fragmented = plain_v1;
    fragmented.flags = FLAG_FRAGMENTED;
    let frag_bytes = fragmented.encode()?;
    assert!(matches!(
        legacy_session.receive_data_bytes(&frag_bytes),
        Err(NegotiationError::FeatureDisallowed {
            profile: WireProfile::Standard,
            feature: "fragmentation",
        })
    ));
    Ok(())
}
