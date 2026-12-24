#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `registry_signals`, `registry_view`, and `listing`.
//! Refs #4406, #20785.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts,
    WORLD_FACTS_FORMAT_VERSION, WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::listing::{ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing};
use id_sync::registry::Registry;
use id_sync::registry_signals::SignalLists;
use id_sync::registry_view::{RegistryFilter, normalized_name, query};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn make_announcement(
    world_key: &SigningKey,
    name: &str,
    tag: &str,
    occupancy: Occupancy,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    SignedAnnouncement::sign(
        world_key,
        Announcement {
            world_id: world_key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("desc-{name}"),
            subject,
            occupancy,
            tags: vec![tag.to_owned()],
            visibility,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq: 1,
            facts_hash,
        },
    )
    .unwrap()
}

proptest! {
    #[test]
    fn normalized_name_is_idempotent_lowercase_and_whitespace_collapsed(
        raw in "[A-Za-z0-9 \t\n]{0,40}"
    ) {
        let norm = normalized_name(&raw);
        prop_assert_eq!(normalized_name(&norm), norm.clone());
        prop_assert!(!norm.starts_with(' '));
        prop_assert!(!norm.ends_with(' '));
        prop_assert!(!norm.contains("  "));
        prop_assert_eq!(norm.clone(), norm.to_lowercase());
    }

    #[test]
    fn verify_listing_enforces_visibility_and_facts_binding_contracts(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let signed_facts = SignedWorldFacts::sign(
            WorldFacts {
                format_version: WORLD_FACTS_FORMAT_VERSION,
                hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
                world: "harbor".to_owned(),
                operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
                epoch: 1,
                ruleset: "rules".to_owned(),
                exercised_capabilities: vec!["chat.say".to_owned()],
                persistence_policy: PersistencePolicy::LocalDurable,
                platform_digest: "00".repeat(32),
                issued_at: NOW,
                expires_at: None,
            },
            &op_key,
        );
        let digest = signed_facts.facts.digest_bytes();

        // Listed world with bound facts verifies and exposes operator.
        let ann = make_announcement(
            &world_key,
            "Harbor",
            "calm",
            Occupancy::HasRoom,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(digest),
        );
        let verified = verify_listing(&ann, Some(&signed_facts), ListingSource::Registry, NOW).unwrap();
        prop_assert_eq!(verified.world_id(), world_key.verifying_key().to_bytes());
        prop_assert_eq!(verified.subject, ListingSubject::World { node_id });
        prop_assert!(matches!(verified.facts, ListingFacts::Verified(_)));
        prop_assert!(verified.operator().is_some());

        // Missing bound facts is refused with FactsMissing.
        prop_assert_eq!(
            verify_listing(&ann, None, ListingSource::Registry, NOW),
            Err(ListingRefusal::FactsMissing)
        );

        // Unlisted world is refused for Registry source, allowed for Direct.
        let unlisted = make_announcement(
            &world_key,
            "Secret",
            "priv",
            Occupancy::HasRoom,
            Visibility::Unlisted,
            Subject::Endpoint { node_id, relay: None },
            None,
        );
        prop_assert_eq!(
            verify_listing(&unlisted, None, ListingSource::Registry, NOW),
            Err(ListingRefusal::UnlistedInRegistry)
        );
        let direct = verify_listing(&unlisted, None, ListingSource::Direct, NOW).unwrap();
        prop_assert_eq!(direct.facts, ListingFacts::Unbound);

        // App announcement binding world facts is refused with FactsOnApp.
        let bad_app = make_announcement(
            &world_key,
            "App",
            "util",
            Occupancy::HasRoom,
            Visibility::Listed,
            Subject::Program { content_hash },
            Some(digest),
        );
        prop_assert_eq!(
            verify_listing(&bad_app, Some(&signed_facts), ListingSource::Direct, NOW),
            Err(ListingRefusal::FactsOnApp)
        );
    }

    #[test]
    fn registry_view_and_signals_agree_on_verified_world_inclusion(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
    ) {
        prop_assume!(reg_seed != world_seed);
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let ann = make_announcement(
            &world_key,
            "Aurora",
            "explore",
            Occupancy::HasRoom,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            None,
        );
        let mut reg = Registry::new(reg_key, "open registry").unwrap();
        reg.include(ann, NOW - 10).unwrap();
        let signed_list = reg.publish(NOW).unwrap();

        let lists = vec![signed_list];
        let signals = SignalLists::verified(&lists).unwrap();
        let curators = signals.curators(&world_id, NOW);
        prop_assert_eq!(curators.len(), 1);

        let all_view = query(&lists, &RegistryFilter::default(), NOW);
        prop_assert_eq!(all_view.lists.len(), 1);
        prop_assert_eq!(all_view.rows.len(), 1);

        // Case-insensitive tag filter matches; mismatched occupancy filters out.
        let tag_filter = RegistryFilter {
            q: String::new(),
            tag: Some("EXPLORE".to_owned()),
            occupancy: Some(Occupancy::HasRoom),
        };
        let matched = query(&lists, &tag_filter, NOW);
        prop_assert_eq!(matched.lists[0].rows.len(), 1);

        let miss_filter = RegistryFilter {
            q: String::new(),
            tag: None,
            occupancy: Some(Occupancy::Full),
        };
        let empty = query(&lists, &miss_filter, NOW);
        prop_assert!(empty.lists[0].rows.is_empty());
    }
}
