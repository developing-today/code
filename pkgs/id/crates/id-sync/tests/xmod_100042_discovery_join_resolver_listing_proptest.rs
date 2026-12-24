#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use proptest::prelude::*;

fn signed_world(
    key: &SigningKey,
    node_id: [u8; 32],
    relay: Option<String>,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: format!("World-{seq}"),
        description: "Cross-module discovery proptest".to_owned(),
        subject: Subject::Endpoint { node_id, relay },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(key, ann).unwrap()
}

proptest! {
    #[test]
    fn arbitrate_highest_seq_flows_into_listing_and_join_route(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        seq_low in 1u64..10_000,
        seq_gap in 1u64..10_000,
        relay_required in any::<bool>(),
        relay_host in "[a-z0-9-]{1,16}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_id = key.verifying_key().to_bytes();
        let relay_url = format!("https://{relay_host}.example.com");
        let seq_high = seq_low + seq_gap;

        let older = signed_world(
            &key,
            node_id,
            Some(relay_url.clone()),
            Visibility::Listed,
            1_000,
            5_000,
            seq_low,
            None,
        );
        let newer = signed_world(
            &key,
            node_id,
            Some(relay_url.clone()),
            Visibility::Listed,
            1_000,
            5_000,
            seq_high,
            None,
        );

        let resolved = arbitrate(
            &world_id,
            vec![
                (Layer::Invite, Offer::Announcement(older)),
                (Layer::Pkarr, Offer::Announcement(newer.clone())),
            ],
            2_500,
        )
        .unwrap();
        prop_assert_eq!(resolved.layer, Layer::Pkarr);
        prop_assert_eq!(resolved.announcement.announcement.seq, seq_high);
        prop_assert!(resolved.considered.contains(&(Layer::Invite, Outcome::Superseded { seq: seq_low })), "condition must hold");
        prop_assert!(resolved.considered.contains(&(Layer::Pkarr, Outcome::Chosen)));

        // Verify resolved announcement as a registry listing.
        let verified = verify_listing(&resolved.announcement, None, ListingSource::Registry, 2_500).unwrap();
        prop_assert_eq!(verified.world_id(), world_id);
        prop_assert_eq!(verified.subject, ListingSubject::World { node_id });
        prop_assert_eq!(verified.facts, ListingFacts::Unbound);

        // Verify facts_state and route_for on the resolved announcement.
        let fs = facts_state(&resolved.announcement.announcement, None);
        prop_assert_eq!(fs.clone(), FactsState::Absent);
        prop_assert!(!fs.is_verified());
        prop_assert_eq!(fs.disclosure(), FACTS_ABSENT_DISCLOSURE);

        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        cfg.relay_required = relay_required;
        let route = route_for(&cfg, Some(relay_url.as_str())).unwrap();
        if relay_required {
            prop_assert_eq!(route.clone(), JoinRoute::RelayOnly { relay: relay_url });
            prop_assert!(!route.opens_direct());
            prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
        } else {
            prop_assert_eq!(route.clone(), JoinRoute::DirectAllowed { relay: Some(relay_url) });
            prop_assert!(route.opens_direct());
            prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
        }
    }

    #[test]
    fn relay_required_without_relay_always_refuses(
        relay_opt in proptest::option::of("[a-z]{1,12}"),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        cfg.relay_required = true;
        let relay_url = relay_opt.map(|h| format!("https://{h}.example.com"));
        match relay_url.as_deref() {
            Some(url) => {
                let route = route_for(&cfg, Some(url)).unwrap();
                prop_assert!(!route.opens_direct());
            }
            None => {
                prop_assert!(route_for(&cfg, None).is_err());
            }
        }
    }

    #[test]
    fn unlisted_announcement_refused_in_registry_but_accepted_direct(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        seq in 1u64..100_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let unlisted = signed_world(&key, node_id, None, Visibility::Unlisted, 100, 1_000, seq, None);

        prop_assert_eq!(
            verify_listing(&unlisted, None, ListingSource::Registry, 500),
            Err(ListingRefusal::UnlistedInRegistry)
        );
        let direct = verify_listing(&unlisted, None, ListingSource::Direct, 500).unwrap();
        prop_assert_eq!(direct.world_id(), key.verifying_key().to_bytes());
    }

    #[test]
    fn bound_facts_hash_without_facts_refused_by_listing(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        facts_hash in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let signed = signed_world(
            &key,
            node_id,
            None,
            Visibility::Listed,
            100,
            1_000,
            7,
            Some(facts_hash),
        );
        prop_assert_eq!(
            verify_listing(&signed, None, ListingSource::Direct, 500),
            Err(ListingRefusal::FactsMissing)
        );
        prop_assert_eq!(
            verify_listing(&signed, None, ListingSource::Registry, 500),
            Err(ListingRefusal::FactsMissing)
        );
    }

    #[test]
    fn arbitrate_order_invariant_across_distinct_seqs(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        s1 in 1u64..5_000,
        d1 in 1u64..5_000,
        d2 in 1u64..5_000,
        reg_key in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_id = key.verifying_key().to_bytes();
        let a = signed_world(&key, node_id, None, Visibility::Listed, 1_000, 5_000, s1, None);
        let b = signed_world(&key, node_id, None, Visibility::Listed, 1_000, 5_000, s1 + d1, None);
        let c = signed_world(&key, node_id, None, Visibility::Listed, 1_000, 5_000, s1 + d1 + d2, None);

        let forward = arbitrate(
            &world_id,
            vec![
                (Layer::Invite, Offer::Announcement(a.clone())),
                (Layer::Pkarr, Offer::Announcement(b.clone())),
                (Layer::Registry(reg_key), Offer::Announcement(c.clone())),
            ],
            2_000,
        )
        .unwrap();
        let reverse = arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_key), Offer::Announcement(c)),
                (Layer::Pkarr, Offer::Announcement(b)),
                (Layer::Invite, Offer::Announcement(a)),
            ],
            2_000,
        )
        .unwrap();

        prop_assert_eq!(forward.announcement, reverse.announcement);
        prop_assert_eq!(forward.layer, Layer::Registry(reg_key));
        prop_assert_eq!(reverse.layer, Layer::Registry(reg_key));
    }
}
