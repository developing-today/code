//! Property-based tests for `id_sync::profile_negotiation`.
//!
//! Covers wire enum bijections and invalid-byte rejection, monotone profile limits
//! and capability masks, `InterestScope` canonical postcard round-trips and profile
//! enforcement, `FrameMetadata` TLV round-trips with foreign TLV preservation, and
//! `NegotiationConfig` validation invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    CAP_KNOWN_MASK, EXT_QOS_TIER, FrameMetadata, InterestScope, NegotiationConfig,
    NegotiationError, QosTier, SyncState, WireProfile,
};
use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR};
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

fn valid_room_id_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,20}"
}

fn valid_scope_for_profile(profile: WireProfile) -> BoxedStrategy<InterestScope> {
    match profile {
        WireProfile::Thin => valid_room_id_strategy()
            .prop_map(InterestScope::SingleRoom)
            .boxed(),
        WireProfile::Standard | WireProfile::Rich | WireProfile::Server => prop_oneof![
            valid_room_id_strategy().prop_map(InterestScope::SingleRoom),
            prop::collection::btree_set(valid_room_id_strategy(), 1..=6)
                .prop_map(|set| InterestScope::Rooms(set.into_iter().collect())),
            Just(InterestScope::Global),
        ]
        .boxed(),
    }
}

proptest! {
    #[test]
    fn wire_enums_bijection_and_invalid_byte_rejection(byte in any::<u8>()) {
        match WireProfile::from_wire(byte) {
            Some(profile) => {
                prop_assert!(byte <= 3);
                prop_assert_eq!(profile.wire(), byte);
            }
            None => prop_assert!(byte > 3),
        }

        match QosTier::from_wire(byte) {
            Some(qos) => {
                prop_assert!(byte <= 3);
                prop_assert_eq!(qos.wire(), byte);
                prop_assert_eq!(qos.priority_rank(), byte);
            }
            None => prop_assert!(byte > 3),
        }

        match SyncState::from_wire(byte) {
            Some(state) => {
                prop_assert!(byte <= 2);
                prop_assert_eq!(state.wire(), byte);
            }
            None => prop_assert!(byte > 2),
        }
    }

    #[test]
    fn profile_limits_and_capabilities_are_monotone(
        a in wire_profile_strategy(),
        b in wire_profile_strategy(),
    ) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let lo_lim = lo.limits();
        let hi_lim = hi.limits();

        prop_assert!(lo_lim.max_frame_bytes <= hi_lim.max_frame_bytes);
        prop_assert!(lo_lim.max_rooms <= hi_lim.max_rooms);
        prop_assert!(lo_lim.max_extensions <= hi_lim.max_extensions);
        prop_assert!(lo_lim.max_tlv_bytes <= hi_lim.max_tlv_bytes);

        let lo_caps = lo.capabilities_mask();
        let hi_caps = hi.capabilities_mask();
        prop_assert_eq!(lo_caps & hi_caps, lo_caps);
        prop_assert_eq!(hi_caps & !CAP_KNOWN_MASK, 0);
    }

    #[test]
    fn interest_scope_canonical_roundtrip_and_trailing_rejection(
        profile in wire_profile_strategy(),
        extra in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let scope = match profile {
            WireProfile::Thin => InterestScope::SingleRoom(String::from("room-alpha")),
            WireProfile::Standard => InterestScope::Rooms(vec![
                String::from("room-a"),
                String::from("room-b"),
            ]),
            WireProfile::Rich | WireProfile::Server => InterestScope::Global,
        };
        prop_assert!(scope.validate_for_profile(profile).is_ok());

        let encoded = scope.encode_canonical().unwrap();
        let decoded = InterestScope::decode_canonical(&encoded).unwrap();
        prop_assert_eq!(decoded, scope);

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&extra);
        let err = InterestScope::decode_canonical(&with_trailing).unwrap_err();
        prop_assert_eq!(err, NegotiationError::TrailingBytes(extra.len()));
    }

    #[test]
    fn interest_scope_thin_and_empty_rooms_validation(
        room_a in valid_room_id_strategy(),
        room_b in valid_room_id_strategy(),
        profile in wire_profile_strategy(),
    ) {
        prop_assert!(InterestScope::SingleRoom(room_a.clone())
            .validate_for_profile(WireProfile::Thin)
            .is_ok());

        prop_assert!(matches!(
            InterestScope::Rooms(vec![room_a.clone(), room_b])
                .validate_for_profile(WireProfile::Thin),
            Err(NegotiationError::InterestViolation(_))
        ));

        prop_assert!(matches!(
            InterestScope::Global.validate_for_profile(WireProfile::Thin),
            Err(NegotiationError::InterestViolation(_))
        ));

        prop_assert!(matches!(
            InterestScope::Rooms(Vec::new()).validate_for_profile(profile),
            Err(NegotiationError::InterestViolation(_))
        ));

        if profile != WireProfile::Thin {
            prop_assert!(matches!(
                InterestScope::Rooms(vec![room_a.clone(), room_a])
                    .validate_for_profile(profile),
                Err(NegotiationError::InterestViolation(_))
            ));
        }
    }

    #[test]
    fn frame_metadata_tlv_roundtrip_preserves_foreign_extensions(
        (profile, scope_opt) in wire_profile_strategy().prop_flat_map(|p| {
            (Just(p), prop::option::of(valid_scope_for_profile(p)))
        }),
        qos in qos_tier_strategy(),
        sync_state in sync_state_strategy(),
        foreign_val in prop::collection::vec(any::<u8>(), 0..=16),
        sender in any::<[u8; 32]>(),
    ) {
        let meta = FrameMetadata {
            profile,
            qos,
            sync_state,
            interest: scope_opt,
        };

        let mut extensions = vec![(0x0010u16, foreign_val.clone())];
        meta.apply_to_extensions(&mut extensions).unwrap();
        prop_assert!(extensions.iter().any(|(k, v)| *k == 0x0010 && v == &foreign_val));

        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender,
            recipient: None,
            stream_id: 1,
            sequence: 1,
            timestamp_ms: 1_700_000_000_000,
            extensions,
            payload: Vec::new(),
        };

        let parsed = FrameMetadata::from_frame(&frame).unwrap();
        prop_assert_eq!(parsed, Some(meta));

        let legacy_frame = FrameV1 {
            extensions: vec![(0x0010u16, foreign_val)],
            ..frame.clone()
        };
        prop_assert_eq!(FrameMetadata::from_frame(&legacy_frame).unwrap(), None);

        let partial_frame = FrameV1 {
            extensions: vec![(EXT_QOS_TIER, vec![qos.wire()])],
            ..frame
        };
        prop_assert_eq!(
            FrameMetadata::from_frame(&partial_frame),
            Err(NegotiationError::MissingProfileMetadata)
        );
    }

    #[test]
    fn negotiation_config_validation_invariants(
        profile in wire_profile_strategy(),
        delta in 1u16..=16u16,
    ) {
        let cfg = NegotiationConfig::for_profile(profile);
        prop_assert!(cfg.validate().is_ok());
        prop_assert!(NegotiationConfig::server_all_profiles().validate().is_ok());

        let mut bad_minor = cfg.clone();
        bad_minor.min_schema_minor = bad_minor.schema_minor.saturating_add(delta);
        prop_assert!(matches!(
            bad_minor.validate(),
            Err(NegotiationError::InvalidConfig(_))
        ));

        let mut empty_profiles = cfg.clone();
        empty_profiles.offered_profiles.clear();
        prop_assert!(matches!(
            empty_profiles.validate(),
            Err(NegotiationError::InvalidConfig(_))
        ));

        let mut bad_bounds = cfg;
        bad_bounds.min_frame_bytes = bad_bounds.max_frame_bytes.saturating_add(1);
        prop_assert!(matches!(
            bad_bounds.validate(),
            Err(NegotiationError::InvalidConfig(_))
        ));
    }
}
