//! Cross-module property-based integration tests for `discovery_client`,
//! `discovery_join`, and `discovery_resolver` (Run 23).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, client_resolver,
    facts_state, route_for,
};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use id_sync::registry::Registry;
use proptest::prelude::*;

fn signed_world(
    seed: u8,
    seq: u64,
    visibility: Visibility,
    issued_at: u64,
    lifetime: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: format!("World-{seed}"),
        description: "discovery audit world".to_owned(),
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: Some("https://relay.example.com".to_owned()),
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["discovery".to_owned()],
        visibility,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann).unwrap()
}

proptest! {
    #[test]
    fn discovery_client_subscribe_unsubscribe_preserves_order_and_dedup(
        ops in prop::collection::vec((any::<bool>(), 0u8..8), 0..48),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut expected: Vec<[u8; 32]> = Vec::new();

        for (is_sub, key_byte) in ops {
            let key = [key_byte; 32];
            if is_sub {
                cfg.subscribe(key);
                if !expected.contains(&key) {
                    expected.push(key);
                }
            } else {
                cfg.unsubscribe(&key);
                expected.retain(|k| k != &key);
            }
            prop_assert_eq!(&cfg.subscribed_registries, &expected);
            for probe in 0u8..8 {
                let k = [probe; 32];
                prop_assert_eq!(cfg.is_subscribed(&k), expected.contains(&k));
            }
        }
    }

    #[test]
    fn discovery_client_visibility_and_route_disclosure_invariants(
        vis_idx in 0u8..3,
        relay_required in any::<bool>(),
        relay in prop::option::of("https://[a-z]{3,10}\\.example\\.com"),
    ) {
        let vis = match vis_idx {
            0 => None,
            1 => Some(Visibility::Unlisted),
            _ => Some(Visibility::Listed),
        };
        if registry_listable(vis) {
            prop_assert!(pkarr_publishable(vis));
        }
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);

        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        cfg.relay_required = relay_required;

        let route = route_for(&cfg, relay.as_deref());
        match (relay_required, relay) {
            (true, None) => prop_assert!(route.is_err()),
            (true, Some(url)) => {
                let r = route.unwrap();
                prop_assert_eq!(r.clone(), JoinRoute::RelayOnly { relay: url });
                prop_assert!(!r.opens_direct());
                prop_assert_eq!(r.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (false, maybe_url) => {
                let r = route.unwrap();
                prop_assert_eq!(r.clone(), JoinRoute::DirectAllowed { relay: maybe_url });
                prop_assert!(r.opens_direct());
                prop_assert_eq!(r.disclosure(), DIRECT_DISCLOSURE);
            }
        }
    }

    #[test]
    fn discovery_resolver_arbitrate_highest_seq_and_layer_tiebreak(
        world_seed in 1u8..=100,
        reg_seed in 101u8..=200,
        invite_seq in 1u64..100,
        pkarr_seq in 1u64..100,
        reg_seq in 1u64..100,
    ) {
        let now = 1_750_000_000u64;
        let a_invite = signed_world(world_seed, invite_seq, Visibility::Listed, now - 10, 3_600);
        let a_pkarr = signed_world(world_seed, pkarr_seq, Visibility::Listed, now - 10, 3_600);
        let a_reg = signed_world(world_seed, reg_seq, Visibility::Listed, now - 10, 3_600);
        let world_id = a_invite.announcement.world_id;
        let reg_layer = Layer::Registry([reg_seed; 32]);

        let offers = vec![
            (reg_layer, Offer::Announcement(a_reg)),
            (Layer::Pkarr, Offer::Announcement(a_pkarr)),
            (Layer::Invite, Offer::Announcement(a_invite)),
        ];
        let res = arbitrate(&world_id, offers, now).unwrap();

        let max_seq = invite_seq.max(pkarr_seq).max(reg_seq);
        prop_assert_eq!(res.announcement.announcement.seq, max_seq);

        let expected_layer = if invite_seq == max_seq {
            Layer::Invite
        } else if pkarr_seq == max_seq {
            Layer::Pkarr
        } else {
            reg_layer
        };
        prop_assert_eq!(res.layer, expected_layer);
        prop_assert_eq!(res.considered.len(), 3);
        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, outcome)| matches!(outcome, Outcome::Chosen))
            .count();
        prop_assert_eq!(chosen_count, 1);

        // Unlisted world offered through a registry layer must be refused.
        let unlisted = signed_world(world_seed, max_seq + 1, Visibility::Unlisted, now - 10, 3_600);
        let refused_only = arbitrate(&world_id, vec![(reg_layer, Offer::Announcement(unlisted))], now);
        prop_assert!(refused_only.is_err());
    }

    #[test]
    fn discovery_join_client_resolver_filters_and_preserves_order(
        seed_a in 1u8..=80,
        seed_b in 81u8..=160,
        seed_c in 161u8..=240,
        now in 1_750_000_000u64..1_760_000_000u64,
    ) {
        let mut reg_a = Registry::new(SigningKey::from_bytes(&[seed_a; 32]), "a").unwrap();
        let mut reg_b = Registry::new(SigningKey::from_bytes(&[seed_b; 32]), "b").unwrap();
        let mut reg_c = Registry::new(SigningKey::from_bytes(&[seed_c; 32]), "c").unwrap();

        let list_a = reg_a.publish(now).unwrap();
        let list_b = reg_b.publish(now).unwrap();
        let list_c = reg_c.publish(now).unwrap();

        let mut cfg = ClientDiscoveryConfig::hosted_with_curated(list_b.list.registry_key);
        cfg.subscribe(list_a.list.registry_key);

        let fetched = vec![list_c, list_a.clone(), list_b.clone(), list_a.clone()];
        let resolver = client_resolver(&cfg, None, fetched);
        let keys: Vec<[u8; 32]> = resolver
            .registries()
            .iter()
            .map(|l| l.list.registry_key)
            .collect();
        prop_assert_eq!(keys, vec![list_b.list.registry_key, list_a.list.registry_key]);

        let world = signed_world(seed_a, 1, Visibility::Listed, now - 5, 3_600);
        let state = facts_state(&world.announcement, None);
        prop_assert_eq!(state.clone(), FactsState::Absent);
        prop_assert!(!state.is_verified());
        prop_assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
    }
}
