//! Property-based audit tests for [`id_sync::profile_negotiation`] (run 20261229-162507).
//!
//! Covers `WireProfile`, `QosTier`, and `SyncState` wire-byte bijections and
//! monotonic resource/capability limits; `InterestScope` canonical postcard
//! round-trips, trailing-byte rejection, and per-profile validation; and
//! `FrameMetadata::apply_to_extensions` idempotency and non-profile TLV preservation.
//!
//! Refs #27689, #4406.

use std::collections::BTreeSet;

use id_sync::profile_negotiation::{
    CAP_KNOWN_MASK, EXT_CHUNK_META, EXT_INTEREST_SCOPE, EXT_QOS_TIER, EXT_SYNC_STATE,
    EXT_WIRE_PROFILE, FrameMetadata, InterestScope, QosTier, SyncState, WireProfile,
    validate_room_id,
};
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

proptest! {
    #[test]
    fn wire_enum_decoders_are_exact_bijections_on_u8(raw in any::<u8>()) {
        match WireProfile::from_wire(raw) {
            Some(profile) => {
                prop_assert!(raw <= 3);
                prop_assert_eq!(profile.wire(), raw);
                prop_assert_eq!(profile.capabilities_mask() & !CAP_KNOWN_MASK, 0);
            }
            None => prop_assert!(raw > 3),
        }

        match QosTier::from_wire(raw) {
            Some(qos) => {
                prop_assert!(raw <= 3);
                prop_assert_eq!(qos.wire(), raw);
                prop_assert_eq!(qos.priority_rank(), raw);
            }
            None => prop_assert!(raw > 3),
        }

        match SyncState::from_wire(raw) {
            Some(state) => {
                prop_assert!(raw <= 2);
                prop_assert_eq!(state.wire(), raw);
            }
            None => prop_assert!(raw > 2),
        }
    }

    #[test]
    fn interest_scope_canonical_round_trip_and_trailing_byte_rejection(
        room_a in "[a-z0-9_-]{1,16}",
        room_b in "[a-z0-9_-]{1,16}",
        extra_byte in any::<u8>(),
        variant in 0u8..=2u8,
    ) {
        let scope = match variant {
            0 => InterestScope::SingleRoom(room_a),
            1 => InterestScope::Rooms(vec![room_a, format!("other-{room_b}")]),
            _ => InterestScope::Global,
        };

        let encoded = scope
            .encode_canonical()
            .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err}")))?;
        let decoded = InterestScope::decode_canonical(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode_canonical failed: {err}")))?;
        prop_assert_eq!(decoded, scope);

        let mut with_trailing = encoded;
        with_trailing.push(extra_byte);
        prop_assert!(InterestScope::decode_canonical(&with_trailing).is_err());
    }

    #[test]
    fn interest_scope_validation_enforces_profile_rules_and_uniqueness(
        profile in wire_profile_strategy(),
        room_a in "[a-z0-9_-]{1,16}",
        room_b_suffix in "[a-z0-9_-]{1,8}",
    ) {
        prop_assert!(validate_room_id(&room_a).is_ok());
        prop_assert!(InterestScope::SingleRoom(room_a.clone()).validate_for_profile(profile).is_ok());

        // Empty Rooms is always rejected.
        prop_assert!(InterestScope::Rooms(Vec::new()).validate_for_profile(profile).is_err());

        // Duplicate room IDs are always rejected.
        let dup_rooms = InterestScope::Rooms(vec![room_a.clone(), room_a.clone()]);
        prop_assert!(dup_rooms.validate_for_profile(profile).is_err());

        // Distinct 2-room set and Global are forbidden on Thin and allowed on Standard+.
        let distinct_rooms = InterestScope::Rooms(vec![room_a.clone(), format!("{room_a}-{room_b_suffix}")]);
        if profile == WireProfile::Thin {
            prop_assert!(distinct_rooms.validate_for_profile(profile).is_err());
            prop_assert!(InterestScope::Global.validate_for_profile(profile).is_err());
        } else {
            prop_assert!(distinct_rooms.validate_for_profile(profile).is_ok());
            prop_assert!(InterestScope::Global.validate_for_profile(profile).is_ok());
        }
    }

    #[test]
    fn frame_metadata_apply_to_extensions_preserves_other_tlvs_and_is_idempotent(
        profile in wire_profile_strategy(),
        qos in qos_tier_strategy(),
        sync_state in sync_state_strategy(),
        room in "[a-z0-9_-]{1,16}",
        include_interest in any::<bool>(),
        chunk_meta in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let meta = FrameMetadata {
            profile,
            qos,
            sync_state,
            interest: if include_interest {
                Some(InterestScope::SingleRoom(room))
            } else {
                None
            },
        };

        let mut extensions = vec![
            (0x0010u16, vec![1, 2, 3]),
            (EXT_CHUNK_META, chunk_meta.clone()),
            (EXT_WIRE_PROFILE, vec![99]),
        ];

        meta.apply_to_extensions(&mut extensions)
            .map_err(|err| TestCaseError::fail(format!("first apply failed: {err}")))?;
        let after_first = extensions.clone();

        meta.apply_to_extensions(&mut extensions)
            .map_err(|err| TestCaseError::fail(format!("second apply failed: {err}")))?;
        prop_assert_eq!(&extensions, &after_first);

        // Non-profile TLVs survive untouched.
        prop_assert!(extensions.contains(&(0x0010u16, vec![1, 2, 3])));
        prop_assert!(extensions.contains(&(EXT_CHUNK_META, chunk_meta)));

        // Profile TLVs appear exactly once with canonical wire bytes.
        let count_key = |target: u16| extensions.iter().filter(|(k, _)| *k == target).count();
        prop_assert_eq!(count_key(EXT_WIRE_PROFILE), 1);
        prop_assert_eq!(count_key(EXT_QOS_TIER), 1);
        prop_assert_eq!(count_key(EXT_SYNC_STATE), 1);
        prop_assert_eq!(
            count_key(EXT_INTEREST_SCOPE),
            usize::from(include_interest)
        );
    }
}

#[test]
fn wire_profile_limits_and_capabilities_are_monotonically_non_decreasing() {
    let ladder = [
        WireProfile::Thin,
        WireProfile::Standard,
        WireProfile::Rich,
        WireProfile::Server,
    ];
    for pair in ladder.windows(2) {
        let lo = pair[0].limits();
        let hi = pair[1].limits();
        assert!(lo.max_frame_bytes <= hi.max_frame_bytes);
        assert!(lo.max_rooms <= hi.max_rooms);
        assert!(lo.max_extensions <= hi.max_extensions);
        assert!(lo.max_tlv_bytes <= hi.max_tlv_bytes);
        let lo_caps = pair[0].capabilities_mask();
        let hi_caps = pair[1].capabilities_mask();
        assert_eq!(lo_caps & !hi_caps, 0);
    }

    let badges: BTreeSet<&'static str> = [
        SyncState::Live.badge_suffix(),
        SyncState::Stale.badge_suffix(),
        SyncState::OfflineAuthored.badge_suffix(),
    ]
    .into_iter()
    .collect();
    assert_eq!(badges.len(), 3);
}
