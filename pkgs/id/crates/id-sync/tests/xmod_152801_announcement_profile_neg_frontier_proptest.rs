//! Cross-module property-based tests for `announcement`,
//! `profile_negotiation`, and `graph_frontier` (Run 20261224-152801).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, MAX_PACKET_BYTES, Occupancy, SignedAnnouncement, Subject,
    Visibility,
};
use id_sync::graph_frontier::GraphFrontier;
use id_sync::profile_negotiation::{
    InterestScope, NegotiationError, QosTier, SyncState, WireProfile,
};
use id_sync::relay_gate::MembershipFrontier;
use proptest::prelude::*;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_visibility() -> impl Strategy<Value = Visibility> {
    prop_oneof![Just(Visibility::Unlisted), Just(Visibility::Listed)]
}

fn arb_wire_profile() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Standard),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
    ]
}

fn arb_qos_tier() -> impl Strategy<Value = QosTier> {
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
    "[a-z][a-z0-9_-]{1,20}"
}

proptest! {
    #[test]
    fn signed_announcement_roundtrips_and_enforces_seq_and_expiry(
        key_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{1,32}",
        desc in "[a-zA-Z0-9 ._-]{0,64}",
        occupancy in arb_occupancy(),
        visibility in arb_visibility(),
        issued_at in 1u64..1_000_000_000u64,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in 0u64..(u64::MAX - 10),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let world_id = key.verifying_key().to_bytes();
        let expires_at = issued_at.saturating_add(lifetime);
        let ann = Announcement {
            world_id,
            name,
            description: desc,
            subject: Subject::Endpoint {
                node_id: node_seed,
                relay: Some("https://relay.example.com".to_owned()),
            },
            occupancy,
            tags: vec!["sync".to_owned(), "world".to_owned()],
            visibility,
            issued_at,
            expires_at,
            seq,
            facts_hash,
        };

        let signed = SignedAnnouncement::sign(&key, ann.clone()).expect("valid announcement signs");
        let bytes = signed.to_bytes().expect("within pkarr budget");
        prop_assert!(bytes.len() <= MAX_PACKET_BYTES);

        let decoded = SignedAnnouncement::from_bytes(&bytes).expect("CBOR round-trips");
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());
        prop_assert!(decoded.verify_at(issued_at).is_ok());
        prop_assert!(decoded.verify_at(expires_at).is_err());

        // Flipping one signature bit must fail strict verification.
        let mut tampered = decoded.clone();
        tampered.signature[0] ^= 0x01;
        prop_assert!(tampered.verify().is_err());

        // Sequence monotonicity: same seq rejected, higher seq accepted.
        prop_assert!(ann.accepts_after(Some(&ann)).is_err());
        let mut next = ann.clone();
        next.seq = seq + 1;
        prop_assert!(next.accepts_after(Some(&ann)).is_ok());
    }

    #[test]
    fn wire_profile_qos_and_sync_state_wire_roundtrips(
        profile in arb_wire_profile(),
        qos in arb_qos_tier(),
        sync_state in arb_sync_state(),
        bad_byte in 4u8..=u8::MAX,
    ) {
        prop_assert_eq!(WireProfile::from_wire(profile.wire()), Some(profile));
        prop_assert_eq!(QosTier::from_wire(qos.wire()), Some(qos));
        prop_assert_eq!(SyncState::from_wire(sync_state.wire()), Some(sync_state));
        prop_assert_eq!(WireProfile::from_wire(bad_byte), None);
        prop_assert_eq!(QosTier::from_wire(bad_byte), None);
        prop_assert_eq!(SyncState::from_wire(bad_byte), None);

        // Limits are monotonically non-decreasing across profiles.
        let thin = WireProfile::Thin.limits();
        let std_l = WireProfile::Standard.limits();
        let rich = WireProfile::Rich.limits();
        let srv = WireProfile::Server.limits();
        prop_assert!(thin.max_frame_bytes <= std_l.max_frame_bytes);
        prop_assert!(std_l.max_frame_bytes <= rich.max_frame_bytes);
        prop_assert!(rich.max_frame_bytes <= srv.max_frame_bytes);
        prop_assert!(thin.max_rooms <= std_l.max_rooms);
        prop_assert!(std_l.max_rooms <= rich.max_rooms);
        prop_assert!(rich.max_rooms <= srv.max_rooms);
    }

    #[test]
    fn interest_scope_canonical_roundtrip_and_thin_profile_guards(
        r1 in arb_room_id(),
        r2 in arb_room_id(),
        trailing in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let single = InterestScope::SingleRoom(r1.clone());
        prop_assert!(single.validate_for_profile(WireProfile::Thin).is_ok());
        let encoded = single.encode_canonical().expect("canonical encode");
        prop_assert_eq!(InterestScope::decode_canonical(&encoded), Ok(single));

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            InterestScope::decode_canonical(&with_trailing),
            Err(NegotiationError::TrailingBytes(_))
        ));

        // Thin profile forbids Global and Rooms scopes.
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Thin).is_err());
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Standard).is_ok());

        let mut rooms = vec![r1.clone()];
        if r2 != r1 {
            rooms.push(r2);
        }
        let multi = InterestScope::Rooms(rooms);
        prop_assert!(multi.validate_for_profile(WireProfile::Thin).is_err());
        prop_assert!(multi.validate_for_profile(WireProfile::Standard).is_ok());
    }

    #[test]
    fn graph_frontier_fails_closed_on_malformed_or_unknown_ids(
        bad_origin in "[g-z!@#]{1,40}",
        bad_group in "[g-z!@#]{1,40}",
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).expect("open store");
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        prop_assert_eq!(frontier.roster_cache_entries(), 0);
        prop_assert_eq!(frontier.roster_cache_payload_bytes(), 0);
        prop_assert!(!frontier.is_authorized(&bad_origin, &bad_group));
        prop_assert_eq!(frontier.roster_len(&bad_group), None);
    }
}
