//! Defensive offline-replay verification tests for `id_sync::profile_negotiation`.
//!
//! Covers `WireProfile` and `QosTier` wire-byte roundtrips and invalid
//! discriminant rejection, initiator/responder handshake negotiation and nonce
//! binding, fail-closed `NonceMismatch` and `SessionState::Rejected` transitions,
//! duplicate-hello and wrong-role rejection, downgrade-floor enforcement, and
//! `InterestScope` per-profile room-count ceilings.
//!
//! Refs #27689.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    CAP_KNOWN_MASK, CapabilityAccept, InterestScope, NegotiationConfig, NegotiationError,
    NegotiationMessage, ProfileSession, QosTier, SessionRole, SessionState, WireProfile,
};
use id_sync::wire_frame::SCHEMA_MAJOR;

#[test]
fn wire_profile_and_qos_tier_roundtrip_and_reject_unknown_discriminants() {
    for profile in [
        WireProfile::Thin,
        WireProfile::Standard,
        WireProfile::Rich,
        WireProfile::Server,
    ] {
        assert_eq!(WireProfile::from_wire(profile.wire()), Some(profile));
        assert_eq!(profile.capabilities_mask() & !CAP_KNOWN_MASK, 0);
    }
    assert_eq!(WireProfile::from_wire(4), None);
    assert_eq!(WireProfile::from_wire(u8::MAX), None);

    for tier in [
        QosTier::ControlCritical,
        QosTier::StateReliable,
        QosTier::PresenceBestEffort,
        QosTier::BulkBackfill,
    ] {
        assert_eq!(QosTier::from_wire(tier.wire()), Some(tier));
    }
    assert!(QosTier::ControlCritical.priority_rank() < QosTier::BulkBackfill.priority_rank());
    assert_eq!(QosTier::from_wire(4), None);
}

#[test]
fn handshake_negotiates_highest_common_profile_and_binds_nonce() {
    let client_cfg = NegotiationConfig::for_profile(WireProfile::Rich);
    let server_cfg = NegotiationConfig::server_all_profiles();
    let mut initiator =
        ProfileSession::new(SessionRole::Initiator, client_cfg, false).expect("initiator");
    let mut responder =
        ProfileSession::new(SessionRole::Responder, server_cfg, false).expect("responder");

    let nonce = [0xab; 16];
    let hello = initiator
        .start_hello([0x01; 32], Some([0x02; 32]), 1_000, nonce)
        .expect("start_hello");
    let (resp_session, accept) = responder
        .accept_hello_frame(&hello, [0x02; 32], Some([0x01; 32]), 1_001)
        .expect("accept_hello_frame");
    let init_session = initiator
        .handle_response_frame(&accept)
        .expect("handle_response_frame");

    assert_eq!(resp_session.profile(), WireProfile::Rich);
    assert_eq!(init_session.profile(), WireProfile::Rich);
    assert_eq!(resp_session.nonce(), nonce);
    assert_eq!(init_session.nonce(), nonce);
    assert!(initiator.active().is_some());
    assert!(responder.active().is_some());
}

#[test]
fn nonce_mismatch_in_accept_frame_fails_closed_and_transitions_to_rejected() {
    let mut initiator = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Standard),
        false,
    )
    .expect("initiator");
    let _hello = initiator
        .start_hello([0x01; 32], None, 1_000, [0x11; 16])
        .expect("start_hello");

    // Replayed CapabilityAccept carrying a different nonce must fail closed.
    let stale_accept = NegotiationMessage::Accept(CapabilityAccept {
        schema_major: SCHEMA_MAJOR,
        schema_minor: 0,
        selected_profile: WireProfile::Standard,
        capabilities: WireProfile::Standard.capabilities_mask(),
        max_frame_bytes: WireProfile::Standard.limits().max_frame_bytes,
        nonce: [0x22; 16],
    })
    .to_frame(0, [0x02; 32], Some([0x01; 32]), 1_002)
    .expect("build stale accept");

    let err = initiator
        .handle_response_frame(&stale_accept)
        .expect_err("nonce mismatch must be rejected");
    assert_eq!(err, NegotiationError::NonceMismatch);
    assert!(matches!(initiator.state(), SessionState::Rejected(_)));
    assert!(initiator.active().is_none());
}

#[test]
fn duplicate_hello_and_wrong_role_calls_are_refused() {
    let mut initiator = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Thin),
        false,
    )
    .expect("initiator");
    let hello = initiator
        .start_hello([0x01; 32], None, 1_000, [0x09; 16])
        .expect("first hello");

    assert_eq!(
        initiator.start_hello([0x01; 32], None, 1_001, [0x0a; 16]),
        Err(NegotiationError::DuplicateNegotiation)
    );
    assert_eq!(
        initiator.accept_hello_frame(&hello, [0x02; 32], None, 1_002),
        Err(NegotiationError::WrongRole)
    );

    let mut responder = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .expect("responder");
    assert_eq!(
        responder.start_hello([0x02; 32], None, 1_000, [0x0b; 16]),
        Err(NegotiationError::WrongRole)
    );
}

#[test]
fn downgrade_floor_violation_fails_closed_on_responder() {
    let mut server_cfg = NegotiationConfig::server_all_profiles();
    server_cfg.required_min_profile = WireProfile::Rich;

    let mut initiator = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Thin),
        false,
    )
    .expect("thin initiator");
    let mut responder =
        ProfileSession::new(SessionRole::Responder, server_cfg, false).expect("rich-min responder");

    let hello = initiator
        .start_hello([0x01; 32], None, 2_000, [0x33; 16])
        .expect("hello");
    let err = responder
        .accept_hello_frame(&hello, [0x02; 32], None, 2_001)
        .expect_err("Thin offer below Rich floor must be refused");
    assert!(matches!(
        err,
        NegotiationError::NoCommonProfile | NegotiationError::DowngradeRefused(_)
    ));
    assert!(matches!(responder.state(), SessionState::Rejected(_)));
}

#[test]
fn interest_scope_enforces_room_ceilings_per_profile() {
    let single = InterestScope::SingleRoom {
        room_id: "room-alpha".to_owned(),
    };
    assert!(single.validate_for_profile(WireProfile::Thin).is_ok());

    let encoded = single.encode_canonical().expect("encode scope");
    let decoded = InterestScope::decode_canonical(&encoded).expect("decode scope");
    assert_eq!(decoded, single);

    // Thin profile permits at most 1 room; 2 rooms must be refused.
    let two_rooms = InterestScope::RoomSet {
        room_ids: vec!["room-1".to_owned(), "room-2".to_owned()],
    };
    assert!(two_rooms.validate_for_profile(WireProfile::Thin).is_err());
    assert!(two_rooms.validate_for_profile(WireProfile::Standard).is_ok());
}
