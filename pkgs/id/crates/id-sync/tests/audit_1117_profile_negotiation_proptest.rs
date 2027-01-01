//! Property-based audit suite for `id_sync::profile_negotiation`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers wire discriminant round-trips and out-of-range rejection for
//! `WireProfile`, `QosTier`, and `SyncState`, monotonic profile limits and
//! capability masks, `InterestScope` canonical encode/decode round-trips and
//! trailing-byte/profile-boundary rejection, full `ProfileSession` handshake
//! convergence, data-frame round-trips, and fail-closed nonce/downgrade/role
//! error paths.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::profile_negotiation::{
    CAP_KNOWN_MASK, CapabilityAccept, FrameMetadata, InterestScope, MAX_ROOM_ID_LEN,
    NegotiationConfig, NegotiationError, NegotiationMessage, ProfileSession, QosTier,
    ReceivedFrame, SessionRole, SessionState, SyncState, WireProfile, validate_room_id,
};
use id_sync::wire_frame::{FrameKind, SCHEMA_MAJOR};
use proptest::prelude::*;

fn arb_profile() -> impl Strategy<Value = WireProfile> {
    prop::sample::select(vec![
        WireProfile::Thin,
        WireProfile::Standard,
        WireProfile::Rich,
        WireProfile::Server,
    ])
}

fn arb_qos() -> impl Strategy<Value = QosTier> {
    prop::sample::select(vec![
        QosTier::ControlCritical,
        QosTier::StateReliable,
        QosTier::PresenceBestEffort,
        QosTier::BulkBackfill,
    ])
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop::sample::select(vec![
        SyncState::Live,
        SyncState::Stale,
        SyncState::OfflineAuthored,
    ])
}

fn arb_room_id() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,24}"
}

proptest! {
    #[test]
    fn wire_enum_discriminants_round_trip_and_reject_invalid(
        profile in arb_profile(),
        qos in arb_qos(),
        sync_state in arb_sync_state(),
        invalid_profile in 4u8..=255u8,
        invalid_qos in 4u8..=255u8,
        invalid_sync in 3u8..=255u8,
    ) {
        prop_assert_eq!(WireProfile::from_wire(profile.wire()), Some(profile));
        prop_assert!(WireProfile::from_wire(invalid_profile).is_none());

        prop_assert_eq!(QosTier::from_wire(qos.wire()), Some(qos));
        prop_assert_eq!(qos.priority_rank(), qos.wire());
        prop_assert!(QosTier::from_wire(invalid_qos).is_none());

        prop_assert_eq!(SyncState::from_wire(sync_state.wire()), Some(sync_state));
        prop_assert!(SyncState::from_wire(invalid_sync).is_none());

        let expected_badge = match sync_state {
            SyncState::Live => "",
            SyncState::Stale => "~",
            SyncState::OfflineAuthored => "*",
        };
        prop_assert_eq!(sync_state.badge_suffix(), expected_badge);
    }

    #[test]
    fn interest_scope_canonical_round_trip_and_trailing_bytes_rejected(
        room in arb_room_id(),
        rooms in prop::collection::btree_set(arb_room_id(), 1..=4),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        prop_assert!(validate_room_id(&room).is_ok());

        let single = InterestScope::SingleRoom(room);
        let single_bytes = single.encode_canonical().unwrap();
        prop_assert_eq!(InterestScope::decode_canonical(&single_bytes).unwrap(), single);

        let mut bad_single = single_bytes;
        bad_single.extend_from_slice(&trailing);
        prop_assert!(matches!(
            InterestScope::decode_canonical(&bad_single),
            Err(NegotiationError::TrailingBytes(_))
        ));

        let room_list: Vec<String> = rooms.into_iter().collect();
        let multi = InterestScope::Rooms(room_list);
        let multi_bytes = multi.encode_canonical().unwrap();
        prop_assert_eq!(InterestScope::decode_canonical(&multi_bytes).unwrap(), multi);

        let global_bytes = InterestScope::Global.encode_canonical().unwrap();
        prop_assert_eq!(
            InterestScope::decode_canonical(&global_bytes).unwrap(),
            InterestScope::Global
        );
    }

    #[test]
    fn handshake_converges_and_data_frames_round_trip(
        profile in arb_profile(),
        qos in arb_qos(),
        sync_state in arb_sync_state(),
        room in arb_room_id(),
        nonce in any::<[u8; 16]>(),
        client_id in any::<[u8; 32]>(),
        server_id in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let client_cfg = NegotiationConfig::for_profile(profile);
        let server_cfg = NegotiationConfig::server_all_profiles();
        prop_assert!(client_cfg.validate().is_ok());
        prop_assert!(server_cfg.validate().is_ok());

        let mut initiator = ProfileSession::new(SessionRole::Initiator, client_cfg, false).unwrap();
        let mut responder = ProfileSession::new(SessionRole::Responder, server_cfg, false).unwrap();

        let hello = initiator
            .start_hello(client_id, Some(server_id), timestamp_ms, nonce)
            .unwrap();
        let (server_session, accept) = responder
            .accept_hello_frame(&hello, server_id, Some(client_id), timestamp_ms)
            .unwrap();
        let client_session = initiator.handle_response_frame(&accept).unwrap();

        prop_assert_eq!(client_session.profile(), profile);
        prop_assert_eq!(server_session.profile(), profile);
        prop_assert_eq!(client_session.schema_minor(), server_session.schema_minor());
        prop_assert_eq!(client_session.capabilities(), server_session.capabilities());
        prop_assert_eq!(client_session.capabilities() & !CAP_KNOWN_MASK, 0);
        prop_assert_eq!(client_session.max_frame_bytes(), server_session.max_frame_bytes());
        prop_assert_eq!(client_session.nonce(), nonce);
        prop_assert_eq!(server_session.nonce(), nonce);

        let meta = FrameMetadata {
            profile,
            qos,
            sync_state,
            interest: Some(InterestScope::SingleRoom(room)),
        };

        // Current contract (`NegotiatedSession::validate_frame`,
        // profile_negotiation.rs): `BulkBackfill` QoS is disallowed under
        // the `Thin` profile and encoding must fail closed with
        // `FeatureDisallowed { profile: Thin, feature: "bulk_backfill_qos" }`.
        // That combination asserts the fail-closed path instead of the
        // round-trip below.
        let encode_result = client_session.encode_frame(
            FrameKind::Direct,
            0,
            client_id,
            Some(server_id),
            stream_id,
            sequence,
            timestamp_ms,
            &meta,
            Vec::new(),
            payload.clone(),
        );
        if profile == WireProfile::Thin && qos == QosTier::BulkBackfill {
            prop_assert_eq!(
                encode_result.unwrap_err(),
                NegotiationError::FeatureDisallowed {
                    profile: WireProfile::Thin,
                    feature: "bulk_backfill_qos",
                }
            );
            return Ok(());
        }
        let encoded = encode_result.unwrap();

        let (decoded_frame, decoded_meta) = server_session.decode_frame(&encoded).unwrap();
        prop_assert_eq!(decoded_frame.payload, payload.clone());
        prop_assert_eq!(decoded_meta, meta.clone());

        let received = responder.receive_data_bytes(&encoded).unwrap();
        match received {
            ReceivedFrame::Negotiated { frame, metadata } => {
                prop_assert_eq!(frame.payload, payload);
                prop_assert_eq!(metadata, meta);
            }
            ReceivedFrame::LegacyStandard { .. } => {
                prop_assert!(false, "expected negotiated frame");
            }
        }
    }

    #[test]
    fn nonce_mismatch_fails_closed_and_transitions_to_rejected(
        profile in arb_profile(),
        nonce in any::<[u8; 16]>(),
        flip_byte in 1u8..=255u8,
        client_id in any::<[u8; 32]>(),
        server_id in any::<[u8; 32]>(),
        timestamp_ms in any::<u64>(),
    ) {
        let client_cfg = NegotiationConfig::for_profile(profile);
        let mut initiator = ProfileSession::new(SessionRole::Initiator, client_cfg, false).unwrap();
        let _hello = initiator
            .start_hello(client_id, Some(server_id), timestamp_ms, nonce)
            .unwrap();

        let mut bad_nonce = nonce;
        bad_nonce[0] ^= flip_byte;
        let forged_accept = NegotiationMessage::Accept(CapabilityAccept {
            schema_major: SCHEMA_MAJOR,
            schema_minor: 0,
            selected_profile: profile,
            capabilities: profile.capabilities_mask(),
            max_frame_bytes: u32::try_from(profile.limits().max_frame_bytes).unwrap(),
            nonce: bad_nonce,
        })
        .to_frame(0, server_id, Some(client_id), timestamp_ms)
        .unwrap();

        let err = initiator.handle_response_frame(&forged_accept).unwrap_err();
        prop_assert!(matches!(err, NegotiationError::NonceMismatch));
        prop_assert!(matches!(initiator.state(), SessionState::Rejected(_)));
    }
}

#[test]
fn profile_monotonicity_downgrade_floor_and_role_guards() {
    let ordered = [
        WireProfile::Thin,
        WireProfile::Standard,
        WireProfile::Rich,
        WireProfile::Server,
    ];
    for pair in ordered.windows(2) {
        let lo = pair[0];
        let hi = pair[1];
        assert!(lo < hi);
        assert!(lo.limits().max_frame_bytes <= hi.limits().max_frame_bytes);
        assert!(lo.limits().max_rooms <= hi.limits().max_rooms);
        assert_eq!(
            lo.capabilities_mask() & hi.capabilities_mask(),
            lo.capabilities_mask()
        );
    }

    // Room ID length boundaries.
    assert!(validate_room_id("").is_err());
    let max_room = "a".repeat(MAX_ROOM_ID_LEN);
    assert!(validate_room_id(&max_room).is_ok());
    let over_room = "a".repeat(MAX_ROOM_ID_LEN + 1);
    assert!(validate_room_id(&over_room).is_err());

    // Thin profile rejects Global interest scope.
    assert!(
        InterestScope::Global
            .validate_for_profile(WireProfile::Thin)
            .is_err()
    );
    let two_rooms: BTreeSet<String> = ["room-a".to_owned(), "room-b".to_owned()].into();
    let multi = InterestScope::Rooms(two_rooms.into_iter().collect());
    assert!(multi.validate_for_profile(WireProfile::Thin).is_err());

    // Responder with Rich floor rejects Thin-only initiator.
    let thin_cfg = NegotiationConfig::for_profile(WireProfile::Thin);
    let rich_cfg = NegotiationConfig::for_profile(WireProfile::Rich);
    let mut initiator = ProfileSession::new(SessionRole::Initiator, thin_cfg, false).unwrap();
    let mut responder = ProfileSession::new(SessionRole::Responder, rich_cfg, false).unwrap();
    let hello = initiator
        .start_hello([1u8; 32], Some([2u8; 32]), 100, [7u8; 16])
        .unwrap();
    assert!(
        responder
            .accept_hello_frame(&hello, [2u8; 32], Some([1u8; 32]), 100)
            .is_err()
    );
    assert!(matches!(responder.state(), SessionState::Rejected(_)));

    // Wrong role guards.
    let mut bad_responder = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    assert!(matches!(
        bad_responder.start_hello([2u8; 32], None, 100, [9u8; 16]),
        Err(NegotiationError::WrongRole)
    ));
}

// ---- fix-forward r11 content-compare union (published/id-sync-audit-1117-profile-negotiation-v2) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn profile_monotonicity_downgrade_floor_and_role_guards_cc11() {
    let ordered = [
        WireProfile::Thin,
        WireProfile::Standard,
        WireProfile::Rich,
        WireProfile::Server,
    ];
    for pair in ordered.windows(2) {
        let lo = pair[0];
        let hi = pair[1];
        assert!(lo < hi);
        assert!(lo.limits().max_frame_bytes <= hi.limits().max_frame_bytes);
        assert!(lo.limits().max_rooms <= hi.limits().max_rooms);
        assert_eq!(
            lo.capabilities_mask() & hi.capabilities_mask(),
            lo.capabilities_mask()
        );
    }

    // Room ID length boundaries.
    assert!(validate_room_id("").is_err());
    let max_room = "a".repeat(MAX_ROOM_ID_LEN);
    assert!(validate_room_id(&max_room).is_ok());
    let over_room = "a".repeat(MAX_ROOM_ID_LEN + 1);
    assert!(validate_room_id(&over_room).is_err());

    // Thin profile rejects Global interest scope.
    assert!(
        InterestScope::Global
            .validate_for_profile(WireProfile::Thin)
            .is_err()
    );
    let two_rooms: BTreeSet<String> = ["room-a".to_owned(), "room-b".to_owned()].into();
    let multi = InterestScope::Rooms(two_rooms.into_iter().collect());
    assert!(multi.validate_for_profile(WireProfile::Thin).is_err());

    // Responder with Rich floor rejects Thin-only initiator.
    let thin_cfg = NegotiationConfig::for_profile(WireProfile::Thin);
    let rich_cfg = NegotiationConfig::for_profile(WireProfile::Rich);
    let mut initiator = ProfileSession::new(SessionRole::Initiator, thin_cfg, false).unwrap();
    let mut responder = ProfileSession::new(SessionRole::Responder, rich_cfg, false).unwrap();
    let hello = initiator
        .start_hello([1u8; 32], Some([2u8; 32]), 100, [7u8; 16])
        .unwrap();
    assert!(
        responder
            .accept_hello_frame(&hello, [2u8; 32], Some([1u8; 32]), 100)
            .is_err()
    );
    assert!(matches!(responder.state(), SessionState::Rejected(_)));

    // Wrong role guards.
    let mut bad_responder = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    assert!(matches!(
        bad_responder.start_hello([2u8; 32], None, 100, [9u8; 16]),
        Err(NegotiationError::WrongRole)
    ));
}
