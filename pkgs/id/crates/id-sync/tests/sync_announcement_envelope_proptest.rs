//! Cross-module property-based tests for `announcement` CBOR/signing bounds
//! and `canonical_envelope` reply-route canonical framing invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, MAX_PACKET_BYTES, Occupancy, SignedAnnouncement, Subject,
    Visibility,
};
use id_sync::canonical_envelope::ReplyRouteV1;
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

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

proptest! {
    #[test]
    fn signed_announcement_cbor_round_trips_and_enforces_expiry_window(
        world_seed in 1u8..=64,
        name in "[a-zA-Z0-9 _-]{1,32}",
        description in "[a-zA-Z0-9 _.,-]{0,64}",
        tags in proptest::collection::vec("[a-z0-9_-]{1,12}", 0..=4),
        occupancy in arb_occupancy(),
        visibility in arb_visibility(),
        issued_at in 1u64..1_900_000_000,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        content_hash in any::<[u8; 32]>(),
    ) {
        let signing_key = key(world_seed);
        let world_id = signing_key.verifying_key().to_bytes();
        let expires_at = issued_at.saturating_add(lifetime);

        let ann = Announcement {
            world_id,
            name,
            description,
            subject: Subject::Program { content_hash },
            occupancy,
            tags,
            visibility,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        };

        let signed = SignedAnnouncement::sign(&signing_key, ann).unwrap();
        let bytes = signed.to_bytes().unwrap();
        prop_assert!(bytes.len() <= MAX_PACKET_BYTES);

        let decoded = SignedAnnouncement::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());
        prop_assert!(decoded.verify_at(issued_at).is_ok());
        prop_assert!(decoded.verify_at(expires_at.saturating_sub(1)).is_ok());
        prop_assert!(decoded.verify_at(expires_at).is_err());
    }

    #[test]
    fn signed_announcement_rejects_wrong_key_and_post_sign_tampering(
        world_seed in 1u8..=32,
        other_seed in 33u8..=64,
        name in "[a-zA-Z0-9_-]{1,24}",
        seq in 0u64..100_000,
        content_hash in any::<[u8; 32]>(),
    ) {
        let world_key = key(world_seed);
        let wrong_key = key(other_seed);
        let ann = Announcement {
            world_id: world_key.verifying_key().to_bytes(),
            name,
            description: "desc".to_owned(),
            subject: Subject::Program { content_hash },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at: 1_000,
            expires_at: 2_000,
            seq,
            facts_hash: None,
        };

        // Signing with a mismatched key must fail at sign time.
        prop_assert!(SignedAnnouncement::sign(&wrong_key, ann.clone()).is_err());

        // Mutating seq after signing must fail verification.
        let mut tampered = SignedAnnouncement::sign(&world_key, ann).unwrap();
        tampered.announcement.seq = tampered.announcement.seq.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn signed_announcement_from_bytes_rejects_over_budget_packets(
        extra in 1usize..=64,
    ) {
        let oversized = vec![0u8; MAX_PACKET_BYTES + extra];
        prop_assert!(SignedAnnouncement::from_bytes(&oversized).is_err());
    }

    #[test]
    fn reply_route_v1_round_trips_hashes_deterministically_and_rejects_trailing_bytes(
        adapter in "[a-z0-9_-]{1,24}",
        address in proptest::collection::vec(any::<u8>(), 0..=48),
        min_security_tier in 0u8..=3,
        correlation in proptest::option::of(proptest::collection::vec(any::<u8>(), 0..=32)),
        trailing in proptest::collection::vec(any::<u8>(), 1..=16),
    ) {
        let route = ReplyRouteV1 {
            adapter,
            address,
            min_security_tier,
            correlation,
        };
        let mut bytes = route.encode().unwrap();
        let decoded = ReplyRouteV1::decode(&bytes).unwrap();
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(decoded.hash().unwrap(), route.hash().unwrap());

        bytes.extend_from_slice(&trailing);
        prop_assert!(ReplyRouteV1::decode(&bytes).is_err());
    }
}
