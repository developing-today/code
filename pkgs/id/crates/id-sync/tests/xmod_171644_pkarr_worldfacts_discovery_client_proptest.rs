//! Cross-module property-based tests for `announcement_pkarr`, `world_facts_pkarr`,
//! and `discovery_client`.
//!
//! Run 37 (`20261223-171644`) — producer-complete, statically audited.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, announcement_records,
    bep44_signable, dns_packet, dns_packet_len, max_signed_announcement_bytes, resolve,
    z32_encode,
};
use id_sync::discovery_client::{
    ClientDiscoveryConfig, direct_connections_allowed, pkarr_publishable, registry_listable,
};
use id_sync::world_facts_pkarr::{FACTS_RECORD_LABEL, facts_records, resolve_facts};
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

proptest! {
    #[test]
    fn pkarr_z32_dns_packet_and_bep44_signable_invariants(
        world_key in any::<[u8; 32]>(),
        signed in prop::collection::vec(any::<u8>(), 1..300),
        ts_a in any::<u64>(),
        ts_b in any::<u64>(),
    ) {
        let z = z32_encode(&world_key);
        prop_assert_eq!(z.len(), 52);
        prop_assert_eq!(z32_encode(&world_key), z);

        let pkt = dns_packet(&world_key, &signed).expect("dns packet within limit");
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);
        prop_assert_eq!(pkt.len(), dns_packet_len(signed.len()));

        let extracted = announcement_records(&pkt, &world_key).expect("extract _ida records");
        prop_assert_eq!(extracted, vec![signed.clone()]);

        // A packet with only _ida has zero _idf facts records.
        let facts = facts_records(&pkt, &world_key).expect("extract _idf records");
        prop_assert!(facts.is_empty());
        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");

        let s1 = bep44_signable(ts_a, &pkt);
        let s2 = bep44_signable(ts_a, &pkt);
        prop_assert_eq!(&s1, &s2);
        if ts_a != ts_b {
            prop_assert_ne!(s1, bep44_signable(ts_b, &pkt));
        }

        // Oversized announcement payload is rejected.
        let too_big = vec![0u8; max_signed_announcement_bytes() + 1];
        prop_assert!(dns_packet(&world_key, &too_big).is_err());
    }

    #[test]
    fn pkarr_publisher_sign_relay_payload_and_resolve_roundtrip(
        seed in any::<[u8; 32]>(),
        name in "[A-Za-z][A-Za-z0-9 ]{0,18}",
        desc in "[A-Za-z0-9 .,_-]{1,32}",
        occ in arb_occupancy(),
        vis in arb_visibility(),
        now_sec in 10_000u64..1_000_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_id = key.verifying_key().to_bytes();
        let ann = Announcement {
            world_id,
            name,
            description: desc,
            subject: Subject::Endpoint {
                node_id: { let mut e = world_id; e[0] ^= 1; e },
                relay: None,
            },
            occupancy: occ,
            tags: vec!["tag1".to_owned()],
            visibility: vis,
            issued_at: now_sec,
            expires_at: now_sec + DEFAULT_LIFETIME_SECONDS,
            seq: 1,
            facts_hash: None,
        };

        let mut publisher = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS)
            .expect("valid publisher");
        prop_assert!(publisher.due(now_sec));
        let item = publisher
            .publish(&ann, now_sec * 1_000_000)
            .expect("publish pkarr item");
        prop_assert!(publisher.next_heartbeat_at().is_some());
        prop_assert!(item.verify(&world_id).is_ok());

        // Relay payload roundtrip preserves item and verifies.
        let wire = item.to_relay_payload();
        let decoded_item = PkarrItem::from_relay_payload(&wire).expect("decode relay payload");
        prop_assert_eq!(decoded_item, item);

        // Resolve recovers the signed announcement; resolve_facts returns None when no facts embedded.
        let resolved = resolve(&world_id, &wire, now_sec + 10).expect("resolve announcement");
        prop_assert_eq!(resolved.announcement.world_id, world_id);
        prop_assert_eq!(resolved.announcement.visibility, vis);
        let maybe_facts = resolve_facts(&world_id, &wire).expect("resolve_facts");
        prop_assert!(maybe_facts.is_none());

        // Direct PkarrItem::sign matches verification.
        let direct_signed = SignedAnnouncement::sign(&key, ann).expect("sign announcement");
        let direct_item = PkarrItem::sign(&key, &direct_signed).expect("sign pkarr item");
        prop_assert!(direct_item.verify(&world_id).is_ok());
    }

    #[test]
    fn discovery_client_subscriptions_and_visibility_gates(
        curated in any::<[u8; 32]>(),
        extra in any::<[u8; 32]>(),
        vis in prop::option::of(arb_visibility()),
        relay_required in any::<bool>(),
    ) {
        prop_assume!(curated != extra);
        let fresh = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(!fresh.is_subscribed(&curated));

        let mut hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(hosted.is_subscribed(&curated));
        prop_assert!(!hosted.is_subscribed(&extra));

        hosted.subscribe(extra);
        prop_assert!(hosted.is_subscribed(&extra));
        hosted.unsubscribe(&extra);
        prop_assert!(!hosted.is_subscribed(&extra));

        // Visibility and relay_required policy invariants.
        prop_assert_eq!(pkarr_publishable(vis), vis.is_some());
        prop_assert_eq!(registry_listable(vis), matches!(vis, Some(Visibility::Listed)));
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);
    }
}
