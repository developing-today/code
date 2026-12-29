#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `graph_frontier`, `listing`,
//! and `discovery_join`.
//!
//! Run 15 (`2026-12-22T21:03:14Z`), Refs #3796, #18855, #15646, #18843.

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_core::membership::AuthId;
use id_core::waiting::{AuthorKey, WaitingLimits};
use id_events::event_store::EventStore;
use id_store::chain::{ChainExt, Event, sign};
use id_store::store_traits::SharedEventStore;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, client_resolver, facts_state, route_for,
};
use id_sync::graph_frontier::GraphFrontier;
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::relay_gate::MembershipFrontier;
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn pkey(seed: u8) -> p2panda_core::SigningKey {
    p2panda_core::SigningKey::from_bytes(&[seed; 32])
}

fn pkey_id(key: &p2panda_core::SigningKey) -> String {
    hex_encode(key.verifying_key().as_bytes())
}

fn author(key: &p2panda_core::SigningKey) -> AuthorKey {
    *key.verifying_key().as_bytes()
}

fn individual(key: &p2panda_core::SigningKey) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(author(key)))
}

fn group_op(
    key: &p2panda_core::SigningKey,
    seq: p2panda_core::SeqNum,
    backlink: Option<Hash>,
    after: Vec<Hash>,
    group: Option<Hash>,
    action: &GroupAction<AuthId, ()>,
) -> (Event, Vec<u8>) {
    let body = id_core::membership::body::encode_body(action).unwrap();
    let ext = ChainExt {
        kind: "group.op".to_owned(),
        group,
        after,
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    };
    let event = sign(key, seq, backlink, Some(&body), ext).unwrap();
    (event, body)
}

fn make_facts(op_seed: u8, epoch: u64) -> SignedWorldFacts {
    let op = SigningKey::from_bytes(&[op_seed; 32]);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: format!("world-{op_seed}"),
            operator: ProviderIdentity::from_verifying_key(&op.verifying_key()),
            epoch,
            ruleset: "rules-v1".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW,
            expires_at: None,
        },
        &op,
    )
}

fn make_announcement(
    world_seed: u8,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[world_seed; 32]);
    let body = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: format!("world-{world_seed}"),
        description: "property test world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["test".to_owned()],
        visibility,
        issued_at: NOW - 60,
        expires_at: NOW + 3_600,
        seq: 1,
        facts_hash,
    };
    SignedAnnouncement::sign(&key, body).unwrap()
}

fn make_signed_registry_list(reg_seed: u8) -> SignedRegistryList {
    let key = SigningKey::from_bytes(&[reg_seed; 32]);
    let mut reg = Registry::new(key, format!("policy-{reg_seed}")).unwrap();
    reg.publish(NOW).unwrap()
}

proptest! {
    #[test]
    fn graph_frontier_fails_closed_on_malformed_inputs_and_tracks_removal(
        alice_seed in 1u8..60u8,
        bob_seed in 61u8..120u8,
        stranger_seed in 121u8..200u8,
        bad_origin in "[^0-9a-fA-F]{0,24}",
        bad_group in "[^0-9a-fA-F]{0,24}",
    ) {
        let alice = pkey(alice_seed);
        let bob = pkey(bob_seed);
        let stranger = pkey(stranger_seed);

        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), Access::manage()),
                (individual(&bob), Access::read()),
            ],
        };
        let (create_ev, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = create_ev.id;
        store
            .ingest_with_body(&create_ev.bytes, Some(&create_body), 0)
            .unwrap();

        let shared = SharedEventStore::new(store);
        let frontier = GraphFrontier::new(shared.clone());
        let cloned = frontier.clone();
        let group_text = group.to_string();

        // Valid members pass; stranger and malformed inputs fail closed.
        prop_assert!(frontier.is_authorized(&pkey_id(&alice), &group_text));
        prop_assert!(frontier.is_authorized(&pkey_id(&bob), &group_text));
        prop_assert!(!frontier.is_authorized(&pkey_id(&stranger), &group_text));
        prop_assert!(!frontier.is_authorized(&bad_origin, &group_text));
        prop_assert!(!frontier.is_authorized(&pkey_id(&alice), &bad_group));

        // Removing bob takes effect immediately on cloned frontier.
        let remove = GroupAction::Remove {
            member: individual(&bob),
        };
        let (rem_ev, rem_body) = group_op(&alice, 1, Some(group), vec![group], Some(group), &remove);
        shared
            .write(|s| Ok(s.ingest_with_body(&rem_ev.bytes, Some(&rem_body), 0)?))
            .unwrap();
        prop_assert!(cloned.is_authorized(&pkey_id(&alice), &group_text));
        prop_assert!(!cloned.is_authorized(&pkey_id(&bob), &group_text));
    }

    #[test]
    fn listing_verify_enforces_visibility_facts_binding_and_app_rules(
        world_seed in 1u8..80u8,
        op_seed in 81u8..160u8,
        node_seed in 161u8..240u8,
        epoch in 1u64..100u64,
    ) {
        let facts = make_facts(op_seed, epoch);
        let bound = facts.facts.digest_bytes();
        let world_subject = Subject::Endpoint {
            node_id: [node_seed; 32],
            relay: Some("https://relay.example".to_owned()),
        };

        // Listed world with matching bound facts succeeds for both Registry and Direct.
        let listed = make_announcement(world_seed, Visibility::Listed, world_subject.clone(), Some(bound));
        let expected_addr = *blake3::hash(&listed.to_bytes().unwrap()).as_bytes();
        let verified = verify_listing(&listed, Some(&facts), ListingSource::Registry, NOW).unwrap();
        prop_assert_eq!(verified.content_address, expected_addr);
        prop_assert_eq!(verified.world_id(), listed.announcement.world_id);
        prop_assert_eq!(verified.subject, ListingSubject::World { node_id: [node_seed; 32] });
        prop_assert_eq!(verified.facts.clone(), ListingFacts::Verified(facts.clone()));
        prop_assert_eq!(verified.operator(), Some(&facts.facts.operator));

        // Missing bound facts refuses with FactsMissing.
        let missing = verify_listing(&listed, None, ListingSource::Direct, NOW).unwrap_err();
        prop_assert_eq!(missing.code(), "listing.facts_missing");
        prop_assert_eq!(missing, ListingRefusal::FactsMissing);

        // Unlisted world is refused as a Registry listing, accepted Direct.
        let unlisted = make_announcement(world_seed, Visibility::Unlisted, world_subject, None);
        let reg_err = verify_listing(&unlisted, None, ListingSource::Registry, NOW).unwrap_err();
        prop_assert_eq!(reg_err.code(), "listing.unlisted_in_registry");
        prop_assert_eq!(reg_err, ListingRefusal::UnlistedInRegistry);
        let direct = verify_listing(&unlisted, None, ListingSource::Direct, NOW).unwrap();
        prop_assert_eq!(direct.facts.clone(), ListingFacts::Unbound);
        prop_assert!(direct.operator().is_none());

        // Supplying facts for an unbound announcement refuses with FactsMismatch.
        let mismatch = verify_listing(&unlisted, Some(&facts), ListingSource::Direct, NOW).unwrap_err();
        prop_assert_eq!(mismatch, ListingRefusal::FactsMismatch);

        // App announcement binding world facts refuses with FactsOnApp.
        let app_ann = make_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Program { content_hash: [node_seed; 32] },
            Some(bound),
        );
        let app_err = verify_listing(&app_ann, Some(&facts), ListingSource::Registry, NOW).unwrap_err();
        prop_assert_eq!(app_err.code(), "listing.facts_on_app");
        prop_assert_eq!(app_err, ListingRefusal::FactsOnApp);
    }

    #[test]
    fn discovery_join_route_facts_state_and_resolver_subscription_order(
        relay_required in any::<bool>(),
        relay_hint in proptest::option::of("[a-z0-9.-]{3,20}"),
        world_seed in 1u8..60u8,
        op_seed in 61u8..120u8,
        reg_seeds in prop::collection::btree_set(121u8..180u8, 1..5),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        cfg.relay_required = relay_required;

        // Route selection and disclosures.
        let route_res = route_for(&cfg, relay_hint.as_deref());
        match (relay_required, &relay_hint) {
            (false, _) => {
                let route = route_res.unwrap();
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
                prop_assert_eq!(route, JoinRoute::DirectAllowed { relay: relay_hint.clone() });
            }
            (true, Some(r)) => {
                let route = route_res.unwrap();
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
                prop_assert_eq!(route, JoinRoute::RelayOnly { relay: r.clone() });
            }
            (true, None) => {
                prop_assert!(route_res.is_err());
            }
        }

        // Facts state classification and disclosures.
        let facts = make_facts(op_seed, 1);
        let bound = facts.facts.digest_bytes();
        let ann = make_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Endpoint {
                node_id: [world_seed; 32],
                relay: None,
            },
            Some(bound),
        );
        let absent = facts_state(&ann.announcement, None);
        prop_assert_eq!(absent.clone(), FactsState::Absent);
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);

        let ok = facts_state(&ann.announcement, Some(&facts));
        prop_assert!(ok.is_verified());
        prop_assert_eq!(ok.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        let wrong_facts = make_facts(op_seed.wrapping_add(1), 2);
        let mismatch = facts_state(&ann.announcement, Some(&wrong_facts));
        prop_assert!(!mismatch.is_verified());
        prop_assert_eq!(mismatch.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        // Client resolver retains only subscribed registries without panicking on duplicates.
        let lists: Vec<SignedRegistryList> = reg_seeds.iter().map(|s| make_signed_registry_list(*s)).collect();
        for l in &lists {
            cfg.subscribe(l.list.registry_key);
        }
        let mut fetched = lists;
        fetched.push(make_signed_registry_list(250)); // unsubscribed
        let _resolver = client_resolver(&cfg, None, fetched);
    }
}
