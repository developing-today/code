//! Cross-module property-based tests for the discovery pipeline:
//! `announcement` -> `registry` -> `discovery_client` -> `discovery_join`
//! (Refs #10705, #10707, #10709, #15646, #4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_client::{
    ClientDiscoveryConfig, direct_connections_allowed, pkarr_publishable, registry_listable,
};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use id_sync::registry::Registry;
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn occupancy_strategy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn visibility_strategy() -> impl Strategy<Value = Visibility> {
    prop_oneof![Just(Visibility::Unlisted), Just(Visibility::Listed)]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// A signed announcement flows into a `Registry` and publishes a verifiable
    /// `SignedRegistryList` iff `registry_listable(Some(visibility))` is true;
    /// `Unlisted` announcements remain `pkarr_publishable` yet are refused at
    /// registry inclusion.
    #[test]
    fn listed_vs_unlisted_announcement_through_registry_and_client_policy(
        world_seed in 1u8..=32,
        reg_seed in 33u8..=64,
        name in "[a-zA-Z0-9_-]{1,24}",
        tags in prop::collection::vec("[a-z0-9]{1,12}", 0..=4),
        occupancy in occupancy_strategy(),
        visibility in visibility_strategy(),
        seq in 1u64..=10_000,
    ) {
        let now = 1_763_500_000u64;
        let world_key = signing_key(world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let announcement = Announcement {
            world_id,
            name,
            description: "cross-module discovery test".to_owned(),
            subject: Subject::Endpoint {
                node_id: world_id,
                relay: Some("https://relay.example.invalid".to_owned()),
            },
            occupancy,
            tags,
            visibility,
            issued_at: now.saturating_sub(60),
            expires_at: now.saturating_add(3600),
            seq,
            facts_hash: None,
        };
        let signed = SignedAnnouncement::sign(&world_key, announcement).unwrap();
        prop_assert!(signed.verify_at(now).is_ok());
        prop_assert!(pkarr_publishable(Some(visibility)));

        let mut registry = Registry::new(signing_key(reg_seed), "open test policy").unwrap();
        let include_res = registry.include(signed.clone(), now);
        if registry_listable(Some(visibility)) {
            let reg_seq = include_res.unwrap();
            prop_assert!(reg_seq >= 1);
            let published = registry.publish(now).unwrap();
            prop_assert!(published.verify_from(&registry.registry_key()).is_ok());
            let entry = published.list.entry(&world_id).unwrap();
            prop_assert_eq!(&entry.announcement, &signed);
        } else {
            prop_assert!(include_res.is_err());
            let published = registry.publish(now).unwrap();
            prop_assert!(published.list.entry(&world_id).is_none());
        }
    }

    /// `route_for` and `facts_state` honor `ClientDiscoveryConfig::relay_required`
    /// and absent pre-join facts consistently across all relay/flag combinations.
    #[test]
    fn route_for_and_facts_state_honest_disclosure_invariants(
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        relay_label in prop::option::of("[a-z0-9]{1,16}"),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.relay_required = relay_required;
        config.facts_required = facts_required;

        let relay_url = relay_label.map(|s| format!("https://{s}.relay.invalid"));
        let route_res = route_for(&config, relay_url.as_deref());

        if relay_required && relay_url.is_none() {
            prop_assert!(route_res.is_err());
        } else {
            let route = route_res.unwrap();
            prop_assert_eq!(route.opens_direct(), direct_connections_allowed(relay_required));
            match (&route, &relay_url) {
                (JoinRoute::RelayOnly { relay }, Some(expected)) => {
                    prop_assert!(relay_required);
                    prop_assert_eq!(relay, expected);
                }
                (JoinRoute::DirectAllowed { relay }, expected) => {
                    prop_assert!(!relay_required);
                    prop_assert_eq!(relay, expected);
                    prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
                }
                _ => prop_assert!(false, "unexpected route variant for inputs"),
            }
        }

        let ann = Announcement {
            world_id: [1u8; 32],
            name: "test".to_owned(),
            description: String::new(),
            subject: Subject::Endpoint {
                node_id: [1u8; 32],
                relay: relay_url,
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at: 100,
            expires_at: 1000,
            seq: 1,
            facts_hash: None,
        };
        let state = facts_state(&ann, None);
        prop_assert_eq!(&state, &FactsState::Absent);
        prop_assert!(!state.is_verified());
        prop_assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
    }
}
