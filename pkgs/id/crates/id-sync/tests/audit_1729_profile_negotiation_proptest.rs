//! Property-based tests for `id_sync::profile_negotiation`:
//! wire-byte round-trips for `WireProfile`/`QosTier`/`SyncState`, canonical
//! `InterestScope` validation and encoding, full `ProfileSession` handshake
//! convergence, and nonce-mismatch/downgrade rejection.

use id_sync::profile_negotiation::{
    CAP_KNOWN_MASK, InterestScope, NegotiationConfig, NegotiationError, ProfileSession, QosTier,
    SessionRole, SessionState, SyncState, WireProfile,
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn wire_profile_qos_sync_state_wire_roundtrips(
        profile in arb_profile(),
        qos in arb_qos(),
        sync_state in arb_sync_state(),
        invalid_profile in 4u8..=255,
    ) {
        prop_assert_eq!(WireProfile::from_wire(profile.wire()), Some(profile));
        prop_assert_eq!(WireProfile::from_wire(invalid_profile), None);
        prop_assert_eq!(QosTier::from_wire(qos.wire()), Some(qos));
        prop_assert_eq!(SyncState::from_wire(sync_state.wire()), Some(sync_state));
        prop_assert_eq!(profile.capabilities_mask() & !CAP_KNOWN_MASK, 0);
    }

    #[test]
    fn interest_scope_canonical_roundtrip_and_thin_restrictions(
        room_id in "[a-z][a-z0-9_-]{1,24}",
        extra in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let single = InterestScope::SingleRoom(room_id.clone());
        prop_assert!(single.validate_for_profile(WireProfile::Thin).is_ok());
        prop_assert!(single.validate_for_profile(WireProfile::Server).is_ok());

        let encoded = match single.encode_canonical() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err}"))),
        };
        let decoded = match InterestScope::decode_canonical(&encoded) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err}"))),
        };
        prop_assert_eq!(decoded, single);

        let mut trailing = encoded;
        trailing.extend_from_slice(&extra);
        prop_assert!(InterestScope::decode_canonical(&trailing).is_err());

        // Global interest is disallowed on Thin but allowed on Standard+.
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Thin).is_err());
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Standard).is_ok());
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Server).is_ok());
    }

    #[test]
    fn profile_session_handshake_converges_on_same_parameters(
        profile in arb_profile(),
        client_id in any::<[u8; 32]>(),
        server_id in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
        ts in 1_000u64..1_000_000_000,
    ) {
        let mut client = match ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(profile),
            false,
        ) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("client new failed: {err}"))),
        };
        let mut server = match ProfileSession::new(
            SessionRole::Responder,
            NegotiationConfig::server_all_profiles(),
            false,
        ) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("server new failed: {err}"))),
        };

        let hello = match client.start_hello(client_id, Some(server_id), ts, nonce) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("start_hello failed: {err}"))),
        };
        let hello_bytes = match hello.encode() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("hello encode failed: {err}"))),
        };
        let (srv_active, accept) = match server.accept_hello_bytes(&hello_bytes, server_id, Some(client_id), ts + 1) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(format!("accept_hello failed: {err}"))),
        };
        let accept_bytes = match accept.encode() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("accept encode failed: {err}"))),
        };
        let cli_active = match client.handle_response_bytes(&accept_bytes) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("handle_response failed: {err}"))),
        };

        prop_assert_eq!(cli_active.profile(), profile);
        prop_assert_eq!(srv_active.profile(), profile);
        prop_assert_eq!(cli_active.nonce(), nonce);
        prop_assert_eq!(srv_active.nonce(), nonce);
        prop_assert_eq!(cli_active.capabilities(), srv_active.capabilities());
        prop_assert_eq!(cli_active.max_frame_bytes(), srv_active.max_frame_bytes());
        prop_assert!(matches!(client.state(), SessionState::Active(_)));
        prop_assert!(matches!(server.state(), SessionState::Active(_)));
    }

    #[test]
    fn profile_session_rejects_disjoint_profile_requirements(
        nonce in any::<[u8; 16]>(),
    ) {
        // Client offers only Thin, server requires Server.
        let mut client = match ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(WireProfile::Thin),
            false,
        ) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("client new failed: {err}"))),
        };
        let mut server = match ProfileSession::new(
            SessionRole::Responder,
            NegotiationConfig::for_profile(WireProfile::Server),
            false,
        ) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("server new failed: {err}"))),
        };

        let hello = match client.start_hello([1u8; 32], Some([2u8; 32]), 1_000, nonce) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("start_hello failed: {err}"))),
        };
        let hello_bytes = match hello.encode() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("hello encode failed: {err}"))),
        };
        let res = server.accept_hello_bytes(&hello_bytes, [2u8; 32], Some([1u8; 32]), 1_001);
        prop_assert!(res.is_err());
        prop_assert!(matches!(server.state(), SessionState::Rejected(_)));
    }
}

#[test]
fn profile_session_rejects_wrong_role_calls() {
    let mut responder = match ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    ) {
        Ok(s) => s,
        Err(err) => {
            assert_eq!(format!("{err}"), "");
            return;
        }
    };
    assert_eq!(
        responder.start_hello([1u8; 32], None, 1_000, [0u8; 16]),
        Err(NegotiationError::WrongRole)
    );
}
