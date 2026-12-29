//! Cross-module property-based tests for the `id-sync` registry view and
//! listing verification pipeline (`registry` + `registry_view` + `listing` +
//! `announcement` + `id_caps::world_facts`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{
    Announcement, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::listing::{ListingFacts, ListingRefusal, ListingSource, verify_listing};
use id_sync::registry::Registry;
use id_sync::registry_view::{
    DetailError, RegistryFilter, detail, normalized_name, query, statements,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes.fill(seed.wrapping_add(71));
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(29).wrapping_add(3);
    SigningKey::from_bytes(&bytes)
}

fn hex_of(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn make_signed_facts(operator_key: &SigningKey, epoch: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor-view".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator_key.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: BASE_NOW,
            expires_at: None,
        },
        operator_key,
    )
}

fn make_announcement(
    world_key: &SigningKey,
    node_key: &SigningKey,
    name: &str,
    tag: &str,
    occupancy: Occupancy,
    visibility: Visibility,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "registry view listing verification pipeline".to_owned(),
        subject: Subject::Endpoint {
            node_id: node_key.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy,
        tags: vec![tag.to_owned()],
        visibility,
        issued_at: BASE_NOW,
        expires_at: BASE_NOW + 86_400,
        seq: 1,
        facts_hash,
    };
    SignedAnnouncement::sign(world_key, ann).expect("sign announcement")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_registry_view_query_detail_statements_and_listing_verify(
        world_seed in 1u8..=40u8,
        node_seed in 41u8..=80u8,
        reg_seed in 81u8..=120u8,
        op_seed in 121u8..=160u8,
        epoch in 1u64..=200u64,
        occupancy in arb_occupancy(),
    ) {
        let world_key = key_from_seed(world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_key = key_from_seed(node_seed);
        let op_key = key_from_seed(op_seed);

        let facts = make_signed_facts(&op_key, epoch);
        let signed = make_announcement(
            &world_key,
            &node_key,
            "  Harbor   View  ",
            "federated",
            occupancy,
            Visibility::Listed,
            Some(facts.facts.digest_bytes()),
        );

        let mut reg = Registry::new(key_from_seed(reg_seed), "open curator").expect("registry");
        reg.include(signed.clone(), BASE_NOW).expect("include");
        let list = reg.publish(BASE_NOW).expect("publish");
        let lists = vec![list.clone()];

        let now = BASE_NOW + 60;
        let filter = RegistryFilter {
            q: "harbor".to_owned(),
            tag: Some("FEDERATED".to_owned()),
            occupancy: Some(occupancy),
        };
        let view = query(&lists, &filter, now);
        prop_assert_eq!(view.rows.len(), 1);
        prop_assert_eq!(view.lists.len(), 1);
        prop_assert!(view.refused.is_empty());

        let reg_hex = hex_of(&list.list.registry_key);
        prop_assert!(view.list(&reg_hex).is_some());

        // Statements returns the same fresh list count.
        let (fresh_lists, refused_lists) = statements(&lists, now);
        prop_assert_eq!(fresh_lists.len(), 1);
        prop_assert!(refused_lists.is_empty());

        // Detail resolves by full hex world_id and rejects non-hex input.
        let world_hex = hex_of(&world_id);
        let det = detail(&lists, &world_hex, now).expect("detail resolves");
        prop_assert_eq!(det.rows.len(), 1);
        prop_assert!(matches!(detail(&lists, "not-hex!", now), Err(DetailError::NotHex(_))));

        // Listing verification succeeds with verified facts and matching operator.
        let listing = verify_listing(&signed, Some(&facts), ListingSource::Registry, now)
            .expect("verify_listing succeeds");
        prop_assert_eq!(listing.world_id(), world_id);
        prop_assert_eq!(listing.operator(), Some(&facts.facts.operator));
        prop_assert!(matches!(listing.facts, ListingFacts::Verified(_)));

        // normalized_name collapses case and surrounding/internal whitespace deterministically.
        prop_assert_eq!(normalized_name("  Harbor   View  "), normalized_name("harbor view"));
    }

    #[test]
    fn prop_unlisted_announcement_refused_in_registry_allowed_direct(
        world_seed in 1u8..=40u8,
        node_seed in 41u8..=80u8,
        occupancy in arb_occupancy(),
    ) {
        let world_key = key_from_seed(world_seed);
        let node_key = key_from_seed(node_seed);

        let unlisted = make_announcement(
            &world_key,
            &node_key,
            "private-haven",
            "invite-only",
            occupancy,
            Visibility::Unlisted,
            None,
        );

        let now = BASE_NOW + 60;
        let reg_res = verify_listing(&unlisted, None, ListingSource::Registry, now);
        prop_assert_eq!(reg_res, Err(ListingRefusal::UnlistedInRegistry));

        let direct = verify_listing(&unlisted, None, ListingSource::Direct, now)
            .expect("direct unlisted allowed");
        prop_assert_eq!(&direct.facts, &ListingFacts::Unbound);
        prop_assert!(direct.operator().is_none());

        // Past expiry fails closed even on Direct source.
        let expired = verify_listing(&unlisted, None, ListingSource::Direct, BASE_NOW + 86_400);
        prop_assert!(matches!(expired, Err(ListingRefusal::Announcement(_))));
    }
}
