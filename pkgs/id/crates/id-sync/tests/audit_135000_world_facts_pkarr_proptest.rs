#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::collection::vec;
use proptest::prelude::*;

fn arb_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("harbor".to_string()),
        Just("citadel".to_string()),
        Just("meadow".to_string()),
        Just("spire".to_string()),
        Just("foundry".to_string()),
    ]
}

fn make_announcement(world_key: &SigningKey, node_seed: [u8; 32], name: &str) -> Announcement {
    let node = SigningKey::from_bytes(&node_seed);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

fn make_facts(
    operator_seed: [u8; 32],
    world_name: &str,
    epoch: u64,
    issued: u64,
) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: format!("{world_name}-rules"),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: issued,
            expires_at: None,
        },
        &operator,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn publish_with_facts_and_resolve_with_facts_roundtrip_verified(
        world_seed in prop::array::uniform32(any::<u8>()),
        node_seed in prop::array::uniform32(any::<u8>()),
        operator_seed in prop::array::uniform32(any::<u8>()),
        world_name in arb_name(),
        epoch in 1u64..10_000u64,
        issued in 1_700_000_000u64..1_800_000_000u64,
        offset in 0u64..DEFAULT_LIFETIME_SECONDS,
    ) {
        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");
        let key = SigningKey::from_bytes(&world_seed);
        let world_bytes = key.verifying_key().to_bytes();
        let ann = make_announcement(&key, node_seed, &world_name);
        let record = make_facts(operator_seed, &world_name, epoch, issued);

        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let item = publisher
            .publish_with_facts(&ann, &record, issued * 1_000_000)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let raw_records = facts_records(&item.dns_packet, &world_bytes)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(raw_records.len(), 1);

        let payload = item.to_relay_payload();
        let (signed, facts) = resolve_with_facts(&world_bytes, &payload, issued + offset)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        prop_assert_eq!(facts.as_ref(), Some(&record));
        prop_assert!(matches!(
            facts_state(&signed.announcement, facts.as_ref()),
            FactsState::Verified(_)
        ));
    }

    #[test]
    fn publish_without_facts_resolves_absent(
        world_seed in prop::array::uniform32(any::<u8>()),
        node_seed in prop::array::uniform32(any::<u8>()),
        world_name in arb_name(),
        issued in 1_700_000_000u64..1_800_000_000u64,
        offset in 0u64..DEFAULT_LIFETIME_SECONDS,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_bytes = key.verifying_key().to_bytes();
        let ann = make_announcement(&key, node_seed, &world_name);

        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let item = publisher
            .publish(&ann, issued * 1_000_000)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let payload = item.to_relay_payload();
        let only_facts = resolve_facts(&world_bytes, &payload)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(only_facts, None);

        let (signed, facts) = resolve_with_facts(&world_bytes, &payload, issued + offset)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(facts, None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));
    }

    #[test]
    fn resolve_facts_rejects_wrong_world_key_and_bit_flips(
        world_seed in prop::array::uniform32(any::<u8>()),
        other_seed in prop::array::uniform32(any::<u8>()),
        node_seed in prop::array::uniform32(any::<u8>()),
        operator_seed in prop::array::uniform32(any::<u8>()),
        world_name in arb_name(),
        flip_idx in 0usize..10_000usize,
        flip_bit in 0u8..8u8,
    ) {
        let issued = 1_763_500_000u64;
        let key = SigningKey::from_bytes(&world_seed);
        let world_bytes = key.verifying_key().to_bytes();
        let other_key = SigningKey::from_bytes(&other_seed);
        let other_bytes = other_key.verifying_key().to_bytes();
        let ann = make_announcement(&key, node_seed, &world_name);
        let record = make_facts(operator_seed, &world_name, 1, issued);

        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let item = publisher
            .publish_with_facts(&ann, &record, issued * 1_000_000)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let payload = item.to_relay_payload();

        if other_bytes != world_bytes {
            prop_assert!(resolve_facts(&other_bytes, &payload).is_err());
        }

        let mut tampered = payload.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 1u8 << flip_bit;
        prop_assert!(resolve_facts(&world_bytes, &tampered).is_err());
    }

    #[test]
    fn resolve_facts_rejects_arbitrary_garbage_payloads(
        world_seed in prop::array::uniform32(any::<u8>()),
        garbage in vec(any::<u8>(), 0..=256),
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_bytes = key.verifying_key().to_bytes();
        prop_assert!(resolve_facts(&world_bytes, &garbage).is_err());
    }

    #[test]
    fn publish_with_facts_refuses_mismatched_prebound_hash_without_consuming_seq(
        world_seed in prop::array::uniform32(any::<u8>()),
        node_seed in prop::array::uniform32(any::<u8>()),
        operator_seed in prop::array::uniform32(any::<u8>()),
        bad_hash in prop::array::uniform32(any::<u8>()),
        world_name in arb_name(),
    ) {
        let issued = 1_763_500_000u64;
        let key = SigningKey::from_bytes(&world_seed);
        let mut ann = make_announcement(&key, node_seed, &world_name);
        let record = make_facts(operator_seed, &world_name, 1, issued);
        prop_assume!(bad_hash != record.facts.digest_bytes());

        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        ann.facts_hash = Some(bad_hash);
        prop_assert!(
            publisher
                .publish_with_facts(&ann, &record, issued * 1_000_000)
                .is_err()
        );

        ann.facts_hash = None;
        let item = publisher
            .publish_with_facts(&ann, &record, issued * 1_000_000)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(item.timestamp_us, issued * 1_000_000);
    }
}
