//! Property-based tests for `id_sync::profile_negotiation` (Crate Audit 1A, Run 0528).
//!
//! Covers `WireProfile`, `QosTier`, and `SyncState` wire-byte bijections,
//! profile limit/capability monotonicity, `InterestScope` canonical postcard
//! round-trips and profile validation rules (including Thin SingleRoom-only
//! enforcement and duplicate-room refusal), and `NegotiationConfig::validate`.

use id_sync::profile_negotiation::{
    CAP_KNOWN_MASK, InterestScope, NegotiationConfig, NegotiationError, QosTier, SyncState,
    WireProfile,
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
    "[a-z0-9_-]{1,16}"
}

fn arb_interest_scope() -> impl Strategy<Value = InterestScope> {
    prop_oneof![
        arb_room_id().prop_map(InterestScope::SingleRoom),
        proptest::collection::hash_set(arb_room_id(), 1..=6)
            .prop_map(|set| InterestScope::Rooms(set.into_iter().collect())),
        Just(InterestScope::Global),
    ]
}

proptest! {
    #[test]
    fn wire_byte_decoders_are_exact_bijections_on_valid_values(byte in any::<u8>()) {
        match WireProfile::from_wire(byte) {
            Some(p) => prop_assert_eq!(p.wire(), byte),
            None => prop_assert!(byte > 3),
        }
        match QosTier::from_wire(byte) {
            Some(q) => prop_assert_eq!(q.wire(), byte),
            None => prop_assert!(byte > 3),
        }
        match SyncState::from_wire(byte) {
            Some(s) => prop_assert_eq!(s.wire(), byte),
            None => prop_assert!(byte > 2),
        }
    }

    #[test]
    fn interest_scope_canonical_round_trip_and_trailing_rejection(
        scope in arb_interest_scope(),
        extra_byte in any::<u8>(),
    ) {
        let encoded = scope
            .encode_canonical()
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let decoded = InterestScope::decode_canonical(&encoded)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(decoded, scope);

        let mut with_trailing = encoded;
        with_trailing.push(extra_byte);
        prop_assert_eq!(
            InterestScope::decode_canonical(&with_trailing),
            Err(NegotiationError::TrailingBytes(1))
        );
    }

    #[test]
    fn interest_scope_validation_enforces_thin_and_duplicate_rules(
        room in arb_room_id(),
        profile in arb_profile(),
    ) {
        // SingleRoom with a valid ID is accepted by every profile.
        prop_assert!(InterestScope::SingleRoom(room.clone()).validate_for_profile(profile).is_ok());

        // Duplicate room in Rooms is always rejected.
        let dup = InterestScope::Rooms(vec![room.clone(), room]);
        prop_assert!(dup.validate_for_profile(profile).is_err());

        // Empty Rooms is always rejected.
        let empty = InterestScope::Rooms(Vec::new());
        prop_assert!(empty.validate_for_profile(profile).is_err());

        // Global is forbidden on Thin, permitted on Standard/Rich/Server.
        prop_assert_eq!(
            InterestScope::Global.validate_for_profile(profile).is_ok(),
            profile != WireProfile::Thin
        );
    }

    #[test]
    fn negotiation_config_for_profile_is_always_valid(profile in arb_profile()) {
        let cfg = NegotiationConfig::for_profile(profile);
        prop_assert!(cfg.validate().is_ok());
        prop_assert_eq!(profile.capabilities_mask() & !CAP_KNOWN_MASK, 0);
    }
}

#[test]
fn profile_limits_are_monotone_from_thin_to_server() {
    let ordered = [
        WireProfile::Thin,
        WireProfile::Standard,
        WireProfile::Rich,
        WireProfile::Server,
    ];
    for pair in ordered.windows(2) {
        let a = pair[0].limits();
        let b = pair[1].limits();
        assert!(a.max_frame_bytes <= b.max_frame_bytes);
        assert!(a.max_rooms <= b.max_rooms);
        assert!(a.max_extensions <= b.max_extensions);
        assert!(a.max_tlv_bytes <= b.max_tlv_bytes);
    }
    assert!(NegotiationConfig::server_all_profiles().validate().is_ok());
}
