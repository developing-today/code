//! Property-based tests for `id_sync::profile_negotiation`.
//!
//! Covers `WireProfile`, `QosTier`, and `SyncState` wire-byte round-trips,
//! monotone `ProfileLimits`, `InterestScope` canonical postcard round-trips
//! and profile enforcement, and `FrameMetadata` TLV round-trips.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    CAP_KNOWN_MASK, FrameMetadata, InterestScope, MAX_ROOM_ID_LEN, NegotiationError, QosTier,
    SyncState, WireProfile, validate_room_id,
};
use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR};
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
    "[a-z0-9_-]{1,24}"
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
        let lo = pair[0].limits();
        let hi = pair[1].limits();
        assert!(lo.max_frame_bytes < hi.max_frame_bytes);
        assert!(lo.max_rooms < hi.max_rooms);
        assert!(lo.max_extensions < hi.max_extensions);
        assert!(lo.max_tlv_bytes < hi.max_tlv_bytes);
    }
    for p in profiles {
        assert_eq!(p.capabilities_mask() & !CAP_KNOWN_MASK, 0);
    }
    assert_eq!(SyncState::Live.badge_suffix(), "");
    assert_eq!(SyncState::Stale.badge_suffix(), "~");
    assert_eq!(SyncState::OfflineAuthored.badge_suffix(), "*");
}

#[test]
fn thin_profile_forbids_rooms_and_global_and_rejects_oversized_room_id() {
    assert!(
        InterestScope::Global
            .validate_for_profile(WireProfile::Thin)
            .is_err()
    );
    assert!(
        InterestScope::Rooms(vec!["lobby".to_owned()])
            .validate_for_profile(WireProfile::Thin)
            .is_err()
    );
    assert!(
        InterestScope::Rooms(Vec::new())
            .validate_for_profile(WireProfile::Standard)
            .is_err()
    );
    assert!(
        InterestScope::Rooms(vec!["dup".to_owned(), "dup".to_owned()])
            .validate_for_profile(WireProfile::Standard)
            .is_err()
    );
    let too_long = "a".repeat(MAX_ROOM_ID_LEN + 1);
    assert!(validate_room_id(&too_long).is_err());
}

proptest! {
    #[test]
    fn wire_byte_discriminants_round_trip_and_reject_unknown(raw in any::<u8>()) {
        match WireProfile::from_wire(raw) {
            Some(p) => {
                prop_assert!(raw <= 3);
                prop_assert_eq!(p.wire(), raw);
            }
            None => prop_assert!(raw > 3),
        }
        match QosTier::from_wire(raw) {
            Some(q) => {
                prop_assert!(raw <= 3);
                prop_assert_eq!(q.wire(), raw);
                prop_assert_eq!(q.priority_rank(), raw);
            }
            None => prop_assert!(raw > 3),
        }
        match SyncState::from_wire(raw) {
            Some(s) => {
                prop_assert!(raw <= 2);
                prop_assert_eq!(s.wire(), raw);
            }
            None => prop_assert!(raw > 2),
        }
    }

    #[test]
    fn interest_scope_canonical_round_trip_and_trailing_bytes_rejected(
        room in arb_room_id(),
        rooms in prop::collection::btree_set(arb_room_id(), 1..8),
        extra in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let scopes = [
            InterestScope::SingleRoom(room),
            InterestScope::Rooms(rooms.into_iter().collect()),
            InterestScope::Global,
        ];
        for scope in &scopes {
            let encoded = scope.encode_canonical().unwrap();
            let decoded = InterestScope::decode_canonical(&encoded).unwrap();
            prop_assert_eq!(&decoded, scope);

            let mut with_trailing = encoded;
            with_trailing.extend_from_slice(&extra);
            prop_assert_eq!(
                InterestScope::decode_canonical(&with_trailing),
                Err(NegotiationError::TrailingBytes(extra.len()))
            );
        }
    }

    #[test]
    fn frame_metadata_round_trips_and_preserves_unrelated_tlvs(
        profile in arb_profile(),
        qos in arb_qos(),
        sync_state in arb_sync_state(),
        room in arb_room_id(),
        include_interest in any::<bool>(),
        reply_route in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let interest = if include_interest {
            Some(InterestScope::SingleRoom(room))
        } else {
            None
        };
        let meta = FrameMetadata {
            profile,
            qos,
            sync_state,
            interest,
        };

        let mut extensions = vec![(0x0010u16, reply_route.clone())];
        meta.apply_to_extensions(&mut extensions).unwrap();

        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: [0u8; 32],
            recipient: None,
            stream_id: 1,
            sequence: 1,
            timestamp_ms: 0,
            extensions,
            payload: Vec::new(),
        };

        let parsed = FrameMetadata::from_frame(&frame).unwrap();
        prop_assert_eq!(parsed, Some(meta));
        prop_assert_eq!(frame.extension(0x0010).unwrap(), Some(reply_route.as_slice()));

        // Legacy frame with no profile metadata TLVs returns Ok(None).
        let legacy = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: [0u8; 32],
            recipient: None,
            stream_id: 1,
            sequence: 1,
            timestamp_ms: 0,
            extensions: vec![(0x0010u16, reply_route)],
            payload: Vec::new(),
        };
        prop_assert_eq!(FrameMetadata::from_frame(&legacy).unwrap(), None);
    }
}
