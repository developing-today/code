//! Property-based tests for `id_sync::profile_negotiation` (`Crate Audit 1A`, `Refs #4406`, `Refs #25105`).
//!
//! Covers `WireProfile`, `QosTier`, and `SyncState` wire-byte round-trips and
//! monotonicity; `InterestScope` canonical postcard round-trips, trailing-byte
//! rejection, and `Thin` profile restrictions; `validate_room_id` bounds; and
//! full initiator/responder `ProfileSession` handshakes across all profiles.

use id_sync::profile_negotiation::{
    CAP_KNOWN_MASK, InterestScope, MAX_ROOM_ID_LEN, NegotiationConfig, NegotiationError,
    ProfileSession, QosTier, SessionRole, SyncState, WireProfile, validate_room_id,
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

fn arb_room_id() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![b'a'..=b'z', b'0'..=b'9', Just(b'-'), Just(b'_')],
        1..=24,
    )
    .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

#[test]
fn profile_limits_and_capabilities_are_monotone() {
    let profiles = [
        WireProfile::Thin,
        WireProfile::Standard,
        WireProfile::Rich,
        WireProfile::Server,
    ];
    for pair in profiles.windows(2) {
        let lo = pair[0];
        let hi = pair[1];
        assert!(lo < hi);
        assert!(lo.limits().max_frame_bytes < hi.limits().max_frame_bytes);
        assert!(lo.limits().max_rooms < hi.limits().max_rooms);
        assert!(lo.limits().max_extensions < hi.limits().max_extensions);
        assert!(lo.limits().max_tlv_bytes < hi.limits().max_tlv_bytes);
        assert_eq!(lo.capabilities_mask() & !hi.capabilities_mask(), 0);
        assert_eq!(hi.capabilities_mask() & !CAP_KNOWN_MASK, 0);
    }
    assert_eq!(SyncState::Live.badge_suffix(), "");
    assert_eq!(SyncState::Stale.badge_suffix(), "~");
    assert_eq!(SyncState::OfflineAuthored.badge_suffix(), "*");
}

proptest! {
    #[test]
    fn wire_enum_roundtrips_and_invalid_bytes_rejected(byte in any::<u8>()) {
        match WireProfile::from_wire(byte) {
            Some(p) => prop_assert_eq!(p.wire(), byte),
            None => prop_assert!(byte > 3),
        }
        match QosTier::from_wire(byte) {
            Some(q) => {
                prop_assert_eq!(q.wire(), byte);
                prop_assert_eq!(q.priority_rank(), byte);
            }
            None => prop_assert!(byte > 3),
        }
        match SyncState::from_wire(byte) {
            Some(s) => prop_assert_eq!(s.wire(), byte),
            None => prop_assert!(byte > 2),
        }
    }

    #[test]
    fn interest_scope_canonical_roundtrip_and_profile_guards(
        room in arb_room_id(),
        room_count in 1_usize..=6_usize,
        trailing in prop::collection::vec(any::<u8>(), 1..=6),
    ) {
        prop_assert!(validate_room_id(&room).is_ok());
        prop_assert!(validate_room_id("").is_err());
        let too_long = "a".repeat(MAX_ROOM_ID_LEN + 1);
        prop_assert!(validate_room_id(&too_long).is_err());

        let rooms: Vec<String> = (0..room_count).map(|i| format!("room-{i}")).collect();
        let scopes = [
            InterestScope::SingleRoom(room),
            InterestScope::Rooms(rooms),
            InterestScope::Global,
        ];
        for scope in &scopes {
            let encoded = match scope.encode_canonical() {
                Ok(b) => b,
                Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err}"))),
            };
            let decoded = match InterestScope::decode_canonical(&encoded) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err}"))),
            };
            prop_assert_eq!(&decoded, scope);

            let mut with_trailing = encoded;
            with_trailing.extend_from_slice(&trailing);
            prop_assert!(InterestScope::decode_canonical(&with_trailing).is_err());
        }

        // Thin profile disallows Global scope and Rooms with > 1 room.
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Thin).is_err());
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Standard).is_ok());
        let multi = InterestScope::Rooms(vec!["r0".to_owned(), "r1".to_owned()]);
        prop_assert!(multi.validate_for_profile(WireProfile::Thin).is_err());
        prop_assert!(multi.validate_for_profile(WireProfile::Standard).is_ok());
    }

    #[test]
    fn profile_session_handshake_negotiates_requested_profile(
        profile in arb_profile(),
        client_id in any::<[u8; 32]>(),
        server_id in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
        ts in 1_u64..=1_000_000_u64,
    ) {
        let client_cfg = NegotiationConfig::for_profile(profile);
        let server_cfg = NegotiationConfig::server_all_profiles();
        prop_assert!(client_cfg.validate().is_ok());
        prop_assert!(server_cfg.validate().is_ok());

        let mut client = match ProfileSession::new(SessionRole::Initiator, client_cfg, false) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("client new failed: {err}"))),
        };
        let mut server = match ProfileSession::new(SessionRole::Responder, server_cfg, false) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("server new failed: {err}"))),
        };

        let hello_frame = match client.start_hello(client_id, Some(server_id), ts, nonce) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("start_hello failed: {err}"))),
        };
        // Duplicate hello on same initiator must fail.
        prop_assert!(matches!(
            client.start_hello(client_id, Some(server_id), ts, nonce),
            Err(NegotiationError::DuplicateNegotiation)
        ));

        let (server_session, accept_frame) = match server.accept_hello_frame(
            &hello_frame,
            server_id,
            Some(client_id),
            ts.saturating_add(1),
        ) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(format!("accept_hello_frame failed: {err}"))),
        };
        let client_session = match client.handle_response_frame(&accept_frame) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("handle_response_frame failed: {err}"))),
        };

        prop_assert_eq!(server_session.profile(), profile);
        prop_assert_eq!(client_session.profile(), profile);
        prop_assert_eq!(server_session.nonce(), nonce);
        prop_assert_eq!(client_session.nonce(), nonce);
        prop_assert_eq!(server_session.capabilities(), client_session.capabilities());
        prop_assert_eq!(server_session.capabilities() & !profile.capabilities_mask(), 0);
        prop_assert!(client_session.max_frame_bytes() <= profile.limits().max_frame_bytes);
        prop_assert!(client.active().is_some());
        prop_assert!(server.active().is_some());
    }
}
