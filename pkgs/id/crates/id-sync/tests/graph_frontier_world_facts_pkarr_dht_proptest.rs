#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based integration tests covering `graph_frontier`, `world_facts_pkarr`,
//! and `dht::directory` in `id-sync`.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::dht::directory::{Directory, validate as validate_dht_selector};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::MembershipFrontier;
use id_sync::world_facts_pkarr::{facts_records, resolve_facts, resolve_with_facts};
use proptest::prelude::*;

const VALID_KINDS: [&str; 6] = ["room", "server", "peer", "presence", "board", "replay"];
const BASE_ISSUED_SECS: u64 = 1_763_500_000;

fn valid_kind_strategy() -> impl Strategy<Value = &'static str> {
    proptest::sample::select(&VALID_KINDS[..])
}

fn valid_name_strategy() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-z0-9_-]{1,64}").unwrap()
}

fn valid_selector_strategy() -> impl Strategy<Value = String> {
    (valid_kind_strategy(), valid_name_strategy())
        .prop_map(|(kind, name)| format!("{kind}:{name}"))
}

fn make_announcement(world_key: &SigningKey, node_seed: [u8; 32], name: String) -> Announcement {
    let node_key = SigningKey::from_bytes(&node_seed);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name,
        description: "property test world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node_key.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["proptest".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

fn make_signed_facts(
    operator_seed: [u8; 32],
    world_name: String,
    epoch: u64,
    ruleset: String,
) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name,
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset,
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: BASE_ISSUED_SECS,
            expires_at: None,
        },
        &operator,
    )
}

proptest! {
    #[test]
    fn dht_validate_accepts_every_valid_kind_and_name(selector in valid_selector_strategy()) {
        prop_assert!(validate_dht_selector(&selector).is_ok());
    }

    #[test]
    fn dht_validate_rejects_unknown_kinds_and_bad_names(
        bad_kind in "[a-z]{1,10}".prop_filter("not a valid kind", |k| !VALID_KINDS.contains(&k.as_str())),
        valid_name in valid_name_strategy(),
        valid_kind in valid_kind_strategy(),
        upper_name in "[A-Z][a-z0-9_-]{0,15}",
        too_long_name in "[a-z0-9]{65,90}",
    ) {
        prop_assert!(validate_dht_selector(&format!("{bad_kind}:{valid_name}")).is_err(), "expected Err");
        prop_assert!(validate_dht_selector(&format!("{valid_kind}:{upper_name}")).is_err(), "expected Err");
        prop_assert!(validate_dht_selector(&format!("{valid_kind}:{too_long_name}")).is_err(), "expected Err");
        prop_assert!(validate_dht_selector(&format!("{valid_kind}:")).is_err(), "expected Err");
        prop_assert!(validate_dht_selector(&valid_name).is_err());
    }

    #[test]
    fn dht_directory_new_enforces_cardinality_and_selector_validity(
        valid_list in proptest::collection::vec(valid_selector_strategy(), 1..=32),
        oversized_list in proptest::collection::vec(valid_selector_strategy(), 33..=40),
    ) {
        prop_assert!(Directory::new(valid_list).is_ok());
        prop_assert!(Directory::new(Vec::new()).is_err());
        prop_assert!(Directory::new(oversized_list).is_err());
        prop_assert!(Directory::new(vec!["room:ok".to_owned(), "bad:NOPE".to_owned()]).is_err());
    }

    #[test]
    fn world_facts_pkarr_roundtrip_and_tamper_fail_closed(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        wrong_world_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{1,20}",
        ruleset in "[a-z][a-z0-9-]{1,20}",
        epoch in 1_u64..10_000,
        flip_idx in 0_usize..256,
    ) {
        prop_assume!(world_seed != wrong_world_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let wrong_pub = SigningKey::from_bytes(&wrong_world_seed)
            .verifying_key()
            .to_bytes();

        let ann = make_announcement(&world_key, node_seed, world_name.clone());
        let facts = make_signed_facts(operator_seed, world_name, epoch, ruleset);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &facts, BASE_ISSUED_SECS * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();

        // Single _idf TXT record exists in the packet.
        let recs = facts_records(&item.dns_packet, &world_pub).unwrap();
        prop_assert_eq!(recs.len(), 1);

        // Full resolution succeeds and verifies against announcement's bound facts_hash.
        let (signed, resolved_facts) =
            resolve_with_facts(&world_pub, &payload, BASE_ISSUED_SECS + 30).unwrap();
        prop_assert_eq!(signed.announcement.facts_hash, Some(facts.facts.digest_bytes()));
        let resolved_facts = resolved_facts.expect("facts record must be present");
        prop_assert_eq!(resolved_facts.facts.digest_bytes(), facts.facts.digest_bytes());
        prop_assert_eq!(
            facts_state(&signed.announcement, Some(&resolved_facts)),
            FactsState::Verified(resolved_facts)
        );

        // Wrong world key fails closed.
        prop_assert!(resolve_facts(&wrong_pub, &payload).is_err());

        // Single-bit flip in relay payload fails closed.
        let mut tampered = payload.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;
        prop_assert!(resolve_with_facts(&world_pub, &tampered, BASE_ISSUED_SECS + 30).is_err());

        // Expired timestamp fails closed on resolve_with_facts.
        let past_expiry = BASE_ISSUED_SECS + u64::from(DEFAULT_LIFETIME_SECONDS) + 120;
        prop_assert!(resolve_with_facts(&world_pub, &payload, past_expiry).is_err());
    }

    #[test]
    fn world_facts_pkarr_absent_facts_resolves_to_none(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{1,20}",
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let ann = make_announcement(&world_key, node_seed, world_name);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher.publish(&ann, BASE_ISSUED_SECS * 1_000_000).unwrap();
        let payload = item.to_relay_payload();

        let (signed, resolved_facts) =
            resolve_with_facts(&world_pub, &payload, BASE_ISSUED_SECS + 15).unwrap();
        prop_assert_eq!(signed.announcement.facts_hash, None);
        prop_assert!(resolved_facts.is_none());
        prop_assert!(resolve_facts(&world_pub, &payload).unwrap().is_none());
    }

    #[test]
    fn graph_frontier_fails_closed_for_malformed_or_unknown_inputs(
        origin in ".*",
        group in ".*",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        prop_assert!(!frontier.is_authorized(&origin, &group));
    }
}
