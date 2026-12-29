//! Cross-module property-based tests for the `id-sync` discovery, resolution,
//! negative-cache, and pre-join planning pipeline (`discovery_client`,
//! `discovery_resolver`, `discovery_join`, `negative_cache`, `announcement`,
//! and `registry`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, client_resolver,
    facts_state, route_for,
};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate, registry_offer};
use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::registry::Registry;
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes.fill(seed.wrapping_add(1));
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(3).wrapping_add(7);
    SigningKey::from_bytes(&bytes)
}

fn make_signed_announcement(
    world_key: &SigningKey,
    node_seed: u8,
    relay: Option<String>,
    visibility: Visibility,
    seq: u64,
    issued_at: u64,
    lifetime: u64,
) -> SignedAnnouncement {
    let node_key = key_from_seed(node_seed);
    let clamped_lifetime = lifetime.clamp(1, MAX_LIFETIME_SECONDS);
    let announcement = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: format!("world-{seq}"),
        description: "cross-module discovery pipeline proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node_key.verifying_key().to_bytes(),
            relay,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned(), "sync".to_owned()],
        visibility,
        issued_at,
        expires_at: issued_at.saturating_add(clamped_lifetime),
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(world_key, announcement).expect("valid announcement signs")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_client_subscription_filters_and_preserves_order(
        sub_seeds in prop::collection::vec(1u8..=12u8, 0..=5),
        extra_seed in 13u8..=20u8,
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(config.is_invite_only());
        prop_assert_eq!(config.subscription_count(), 0);

        let mut unique_keys = Vec::new();
        for seed in &sub_seeds {
            let key = key_from_seed(*seed).verifying_key().to_bytes();
            config.subscribe(key);
            if !unique_keys.contains(&key) {
                unique_keys.push(key);
            }
        }

        prop_assert_eq!(config.subscription_count(), unique_keys.len());
        prop_assert_eq!(config.is_invite_only(), unique_keys.is_empty());
        for key in &unique_keys {
            prop_assert!(config.is_subscribed(key));
        }

        // Build signed lists in reverse order plus an unsubscribed registry and a duplicate.
        let mut fetched = Vec::new();
        let mut extra_reg = Registry::new(key_from_seed(extra_seed), "extra policy")
            .expect("extra registry");
        fetched.push(extra_reg.publish(BASE_NOW).expect("publish extra"));

        for seed in sub_seeds.iter().rev() {
            let mut reg = Registry::new(key_from_seed(*seed), "sub policy")
                .expect("sub registry");
            fetched.push(reg.publish(BASE_NOW).expect("publish sub"));
        }

        let resolver = client_resolver(&config, None, fetched);
        let resolved_keys: Vec<[u8; 32]> = resolver
            .registries()
            .iter()
            .map(|list| list.list.registry_key)
            .collect();
        prop_assert_eq!(resolved_keys, unique_keys);

        // Unsubscribing every key returns the config to invite-only mode.
        for key in &config.subscribed_registries.clone() {
            config.unsubscribe(key);
            prop_assert!(!config.is_subscribed(key));
        }
        prop_assert!(config.is_invite_only());
    }

    #[test]
    fn prop_arbitrate_highest_seq_and_layer_tiebreak(
        world_seed in 1u8..=40u8,
        reg_seed in 41u8..=80u8,
        invite_seq in 1u64..=50u64,
        pkarr_seq in 1u64..=50u64,
        reg_seq in 1u64..=50u64,
    ) {
        let world_key = key_from_seed(world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let invite_ann = make_signed_announcement(
            &world_key,
            100,
            Some("https://relay.example.com".to_owned()),
            Visibility::Listed,
            invite_seq,
            BASE_NOW,
            3_600,
        );
        let pkarr_ann = make_signed_announcement(
            &world_key,
            101,
            Some("https://relay.example.com".to_owned()),
            Visibility::Listed,
            pkarr_seq,
            BASE_NOW,
            3_600,
        );
        let reg_ann = make_signed_announcement(
            &world_key,
            102,
            Some("https://relay.example.com".to_owned()),
            Visibility::Listed,
            reg_seq,
            BASE_NOW,
            3_600,
        );

        let reg_key = key_from_seed(reg_seed);
        let mut registry = Registry::new(reg_key, "open test policy").expect("registry");
        registry.include(reg_ann, BASE_NOW).expect("include listed");
        let published = registry.publish(BASE_NOW).expect("publish list");
        let reg_id = published.list.registry_key;
        let reg_offer = registry_offer(&published, &world_id);

        // Intentionally supply offers out of Layer order to verify deterministic sorting.
        let offers = vec![
            (Layer::Registry(reg_id), reg_offer),
            (Layer::Pkarr, Offer::Announcement(pkarr_ann)),
            (Layer::Invite, Offer::Announcement(invite_ann)),
        ];
        let res = arbitrate(&world_id, offers, BASE_NOW + 10).expect("arbitration succeeds");

        let max_seq = invite_seq.max(pkarr_seq).max(reg_seq);
        prop_assert_eq!(res.announcement.announcement.seq, max_seq);

        let expected_layer = if invite_seq == max_seq {
            Layer::Invite
        } else if pkarr_seq == max_seq {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_id)
        };
        prop_assert_eq!(res.layer, expected_layer);
        prop_assert_eq!(res.considered.len(), 3);

        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, outcome)| matches!(outcome, Outcome::Chosen))
            .count();
        prop_assert_eq!(chosen_count, 1);

        // Once expired (now >= expires_at), all offers are refused and arbitration fails.
        let expired_offers = vec![(
            Layer::Registry(reg_id),
            registry_offer(&published, &world_id),
        )];
        prop_assert!(arbitrate(&world_id, expired_offers, BASE_NOW + 3_600).is_err());
    }

    #[test]
    fn prop_delisted_feeds_negative_cache_ttl_and_budget(
        world_seed in 1u8..=40u8,
        reg_seed in 41u8..=80u8,
        ttl in 1u64..=3_600u64,
        elapsed_before in 0u64..=3_599u64,
    ) {
        let world_key = key_from_seed(world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let mut registry = Registry::new(key_from_seed(reg_seed), "strict policy")
            .expect("registry");
        registry
            .delist(world_id, "policy violation", BASE_NOW)
            .expect("delist world");
        let published = registry.publish(BASE_NOW).expect("publish delisted");

        let offer = registry_offer(&published, &world_id);
        prop_assert_eq!(offer.clone(), Offer::Delisted("policy violation".to_owned()));

        let err = arbitrate(
            &world_id,
            vec![
                (Layer::Pkarr, Offer::Absent),
                (Layer::Registry(published.list.registry_key), offer),
            ],
            BASE_NOW + 1,
        );
        prop_assert!(err.is_err());

        // Record the failed resolution in NegativeResolutionCache and check TTL + budget invariants.
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        cache.insert(world_id, BASE_NOW, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert_eq!(
            cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
            cache.budget_bytes()
        );

        let probe_before = BASE_NOW.saturating_add(elapsed_before % ttl);
        prop_assert!(cache.contains(&world_id, probe_before));

        let at_expiry = BASE_NOW.saturating_add(ttl);
        prop_assert!(!cache.contains(&world_id, at_expiry));
        prop_assert_eq!(cache.prune_expired(at_expiry), 0);
        prop_assert!(cache.is_empty());
    }

    #[test]
    fn prop_route_for_and_facts_absent_invariants(
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        has_relay in any::<bool>(),
        world_seed in 1u8..=40u8,
    ) {
        let config = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);

        prop_assert_eq!(
            config.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        prop_assert_eq!(config.allows_direct_connections(), !relay_required);
        prop_assert_eq!(
            config.relay_disclosure(),
            if relay_required {
                Some(RELAY_REQUIRED_DISCLOSURE)
            } else {
                None
            }
        );

        let relay_hint = if has_relay {
            Some("https://relay.example.com")
        } else {
            None
        };
        let route_res = route_for(&config, relay_hint);
        match (relay_required, has_relay) {
            (true, false) => prop_assert!(route_res.is_err()),
            (true, true) => {
                let route = route_res.expect("relay-only route succeeds");
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
                prop_assert_eq!(
                    route,
                    JoinRoute::RelayOnly {
                        relay: "https://relay.example.com".to_owned(),
                    }
                );
            }
            (false, _) => {
                let route = route_res.expect("direct-allowed route succeeds");
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
        }

        // Absent pre-join facts always yield FactsState::Absent with the absent warning disclosure.
        let world_key = key_from_seed(world_seed);
        let signed = make_signed_announcement(
            &world_key,
            99,
            relay_hint.map(str::to_owned),
            Visibility::Unlisted,
            1,
            BASE_NOW,
            600,
        );
        let state = facts_state(&signed.announcement, None);
        prop_assert!(!state.is_verified());
        prop_assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
        prop_assert_eq!(state, FactsState::Absent);

        // Visibility publishing predicates.
        prop_assert!(!pkarr_publishable(None));
        prop_assert!(pkarr_publishable(Some(Visibility::Unlisted)));
        prop_assert!(pkarr_publishable(Some(Visibility::Listed)));
        prop_assert!(!registry_listable(None));
        prop_assert!(!registry_listable(Some(Visibility::Unlisted)));
        prop_assert!(registry_listable(Some(Visibility::Listed)));
    }
}
