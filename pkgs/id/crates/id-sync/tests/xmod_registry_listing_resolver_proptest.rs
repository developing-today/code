#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based invariants for `registry`, `listing`,
//! `discovery_resolver`, and `negative_cache`.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{
    Layer, Offer, Outcome, arbitrate, registry_offer, search, search_filtered,
};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::registry::{Registry, SignedRegistryList};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn signed_announcement(
    world_key: &SigningKey,
    name: &str,
    occupancy: Occupancy,
    visibility: Visibility,
    seq: u64,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let body = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "proptest world".to_owned(),
        subject,
        occupancy,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at: NOW - 60,
        expires_at: NOW + 3_600,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(world_key, body).unwrap()
}

fn world_subject(node_seed: u8) -> Subject {
    Subject::Endpoint {
        node_id: SigningKey::from_bytes(&[node_seed; 32])
            .verifying_key()
            .to_bytes(),
        relay: None,
    }
}

fn make_world_facts(op_key: &SigningKey, epoch: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset: "rules-v1".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW,
            expires_at: None,
        },
        op_key,
    )
}

proptest! {
    #[test]
    fn prop_registry_publish_roundtrip_and_resolver_arbitration(
        world_seed in 1_u8..80,
        reg_a_seed in 81_u8..150,
        reg_b_seed in 151_u8..220,
        seq_a in 1_u64..50,
        seq_b in 1_u64..50,
    ) {
        let world_key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_id = world_key.verifying_key().to_bytes();
        let reg_a_key = SigningKey::from_bytes(&[reg_a_seed; 32]);
        let reg_b_key = SigningKey::from_bytes(&[reg_b_seed; 32]);

        let ann_a = signed_announcement(
            &world_key,
            "world-a",
            Occupancy::HasRoom,
            Visibility::Listed,
            seq_a,
            world_subject(9),
            None,
        );
        let ann_b = signed_announcement(
            &world_key,
            "world-b",
            Occupancy::NearFull,
            Visibility::Listed,
            seq_b,
            world_subject(10),
            None,
        );

        let mut reg_a = Registry::new(reg_a_key.clone(), "policy-a").unwrap();
        reg_a.include(ann_a, NOW).unwrap();
        let pub_a = reg_a.publish(NOW).unwrap();
        let rt_a = SignedRegistryList::from_bytes(&pub_a.to_bytes().unwrap()).unwrap();
        rt_a.verify_from(&reg_a_key.verifying_key().to_bytes()).unwrap();

        let mut reg_b = Registry::new(reg_b_key.clone(), "policy-b").unwrap();
        reg_b.include(ann_b, NOW).unwrap();
        let pub_b = reg_b.publish(NOW).unwrap();
        let rt_b = SignedRegistryList::from_bytes(&pub_b.to_bytes().unwrap()).unwrap();
        rt_b.verify_from(&reg_b_key.verifying_key().to_bytes()).unwrap();

        let layer_a = Layer::Registry(rt_a.list.registry_key);
        let layer_b = Layer::Registry(rt_b.list.registry_key);
        let res = arbitrate(
            &world_id,
            vec![
                (layer_b, registry_offer(&rt_b, &world_id)),
                (layer_a, registry_offer(&rt_a, &world_id)),
            ],
            NOW,
        )
        .unwrap();

        let expected_seq = seq_a.max(seq_b);
        prop_assert_eq!(res.announcement.announcement.seq, expected_seq);
        if seq_a > seq_b {
            prop_assert_eq!(res.layer, layer_a);
        } else if seq_b > seq_a {
            prop_assert_eq!(res.layer, layer_b);
        } else {
            prop_assert_eq!(res.layer, layer_a.min(layer_b));
        }

        // Exactly one layer is Outcome::Chosen.
        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, outcome)| *outcome == Outcome::Chosen)
            .count();
        prop_assert_eq!(chosen_count, 1);
    }

    #[test]
    fn prop_registry_delist_and_negative_cache_ttl(
        world_seed in 1_u8..120,
        reg_seed in 121_u8..240,
        ttl in 1_u64..1_000,
        dt in 0_u64..1_500,
    ) {
        let world_key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_id = world_key.verifying_key().to_bytes();
        let reg_key = SigningKey::from_bytes(&[reg_seed; 32]);

        let mut reg = Registry::new(reg_key, "policy").unwrap();
        let ann = signed_announcement(
            &world_key,
            "delist-me",
            Occupancy::HasRoom,
            Visibility::Listed,
            1,
            world_subject(12),
            None,
        );
        reg.include(ann, NOW).unwrap();
        reg.delist(world_id, "operator-removed", NOW + 1).unwrap();
        let published = reg.publish(NOW + 2).unwrap();

        let offer = registry_offer(&published, &world_id);
        prop_assert_eq!(offer.clone(), Offer::Delisted("operator-removed".to_owned()));

        let layer = Layer::Registry(published.list.registry_key);
        prop_assert!(arbitrate(&world_id, vec![(layer, offer)], NOW + 2).is_err());

        let mut cache = NegativeResolutionCache::new();
        cache.insert(world_id, NOW + 2, ttl);
        prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);

        let query_time = NOW + 2 + dt;
        let expected_hit = dt < ttl;
        prop_assert_eq!(cache.contains(&world_id, query_time), expected_hit);
    }

    #[test]
    fn prop_listing_verification_visibility_and_facts_binding(
        world_seed in 1_u8..100,
        op_seed in 101_u8..200,
        epoch in 1_u64..100,
        unlisted in any::<bool>(),
    ) {
        let world_key = SigningKey::from_bytes(&[world_seed; 32]);
        let op_key = SigningKey::from_bytes(&[op_seed; 32]);
        let facts = make_world_facts(&op_key, epoch);
        let facts_digest = facts.facts.digest_bytes();
        let vis = if unlisted {
            Visibility::Unlisted
        } else {
            Visibility::Listed
        };

        let ann = signed_announcement(
            &world_key,
            "bound-world",
            Occupancy::HasRoom,
            vis,
            1,
            world_subject(15),
            Some(facts_digest),
        );

        // Direct lookup succeeds with matching facts.
        let direct = verify_listing(&ann, Some(&facts), ListingSource::Direct, NOW).unwrap();
        prop_assert_eq!(direct.world_id(), world_key.verifying_key().to_bytes());
        prop_assert_eq!(
            direct.operator(),
            Some(&ProviderIdentity::from_verifying_key(&op_key.verifying_key()))
        );
        let expected_addr = *blake3::hash(&ann.to_bytes().unwrap()).as_bytes();
        prop_assert_eq!(direct.content_address, expected_addr);
        prop_assert!(matches!(direct.facts, ListingFacts::Verified(_)));
        prop_assert!(matches!(direct.subject, ListingSubject::World { .. }), "expected World");

        // Missing facts when bound -> FactsMissing.
        prop_assert_eq!(
            verify_listing(&ann, None, ListingSource::Direct, NOW),
            Err(ListingRefusal::FactsMissing)
        );

        // Unlisted world in Registry -> UnlistedInRegistry; Listed -> Ok.
        let reg_res = verify_listing(&ann, Some(&facts), ListingSource::Registry, NOW);
        if unlisted {
            prop_assert_eq!(reg_res, Err(ListingRefusal::UnlistedInRegistry));
        } else {
            prop_assert!(reg_res.is_ok());
        }

        // App announcement binding world facts -> FactsOnApp.
        let app_ann = signed_announcement(
            &world_key,
            "app-item",
            Occupancy::HasRoom,
            Visibility::Listed,
            2,
            Subject::Program {
                content_hash: [0xAB; 32],
            },
            Some(facts_digest),
        );
        prop_assert_eq!(
            verify_listing(&app_ann, Some(&facts), ListingSource::Direct, NOW),
            Err(ListingRefusal::FactsOnApp)
        );
    }

    #[test]
    fn prop_search_filtered_occupancy_and_dedup(
        seq_low in 1_u64..20,
        seq_delta in 1_u64..20,
        occ_idx in 0_u8..3,
    ) {
        let target_occ = match occ_idx {
            0 => Occupancy::HasRoom,
            1 => Occupancy::NearFull,
            _ => Occupancy::Full,
        };
        let other_occ = match occ_idx {
            0 => Occupancy::Full,
            1 => Occupancy::HasRoom,
            _ => Occupancy::NearFull,
        };

        let w1 = SigningKey::from_bytes(&[31; 32]);
        let w2 = SigningKey::from_bytes(&[32; 32]);
        let r1_key = SigningKey::from_bytes(&[41; 32]);
        let r2_key = SigningKey::from_bytes(&[42; 32]);

        let mut r1 = Registry::new(r1_key, "r1").unwrap();
        r1.include(
            signed_announcement(&w1, "alpha-world", other_occ, Visibility::Listed, seq_low, world_subject(1), None),
            NOW,
        )
        .unwrap();
        r1.include(
            signed_announcement(&w2, "beta-world", other_occ, Visibility::Listed, 1, world_subject(2), None),
            NOW,
        )
        .unwrap();
        let list1 = r1.publish(NOW).unwrap();

        let mut r2 = Registry::new(r2_key, "r2").unwrap();
        r2.include(
            signed_announcement(
                &w1,
                "alpha-world",
                target_occ,
                Visibility::Listed,
                seq_low + seq_delta,
                world_subject(1),
                None,
            ),
            NOW,
        )
        .unwrap();
        let list2 = r2.publish(NOW).unwrap();

        let lists = [list1, list2];
        let all = search(&lists, "world", NOW);
        let unfiltered = search_filtered(&lists, "world", None, NOW);
        prop_assert_eq!(all.len(), 2);
        prop_assert_eq!(all.clone(), unfiltered);

        // w1 deduplicates to the higher seq from list2.
        let alpha = all
            .iter()
            .find(|e| e.announcement.announcement.world_id == w1.verifying_key().to_bytes())
            .unwrap();
        prop_assert_eq!(alpha.announcement.announcement.seq, seq_low + seq_delta);

        // Filtering by target_occ returns only entries matching target_occ.
        let filtered = search_filtered(&lists, "world", Some(target_occ), NOW);
        prop_assert_eq!(filtered.len(), 1);
        prop_assert_eq!(filtered[0].announcement.announcement.occupancy, target_occ);
        prop_assert_eq!(filtered[0].announcement.announcement.seq, seq_low + seq_delta);
    }
}
