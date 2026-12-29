//! Property-based tests for `id_sync::world_facts_pkarr`
//! (Run 130 audit, Refs #18843, #4406).

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{FACTS_RECORD_LABEL, resolve_facts, resolve_with_facts};
use proptest::prelude::*;

fn make_fields(world_key: &SigningKey, node_id: [u8; 32]) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "harbor-r130".to_owned(),
        description: "property-tested pkarr facts".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["calm".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

fn make_facts(op_key: &SigningKey, epoch: u64, issued: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor-r130".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: issued,
            expires_at: None,
        },
        op_key,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn publish_with_facts_roundtrips_and_verifies_via_resolve_with_facts(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in any::<u64>(),
        issued in 1_000_000u64..2_000_000_000u64,
        offset in 0u64..3_500u64,
    ) {
        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_vk = world_key.verifying_key().to_bytes();
        let op_key = SigningKey::from_bytes(&op_seed);
        let fields = make_fields(&world_key, node_id);
        let record = make_facts(&op_key, epoch, issued);

        let Ok(mut publisher) = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS) else {
            return Err(TestCaseError::fail("publisher init must succeed"));
        };
        let Ok(item) = publisher.publish_with_facts(&fields, &record, issued.saturating_mul(1_000_000)) else {
            return Err(TestCaseError::fail("publish_with_facts must succeed"));
        };
        let payload = item.to_relay_payload();
        let now = issued.saturating_add(offset);

        let Ok((signed, facts)) = resolve_with_facts(&world_vk, &payload, now) else {
            return Err(TestCaseError::fail("resolve_with_facts must succeed"));
        };
        prop_assert_eq!(signed.announcement.facts_hash, Some(record.facts.digest_bytes()));
        prop_assert_eq!(facts.clone(), Some(record.clone()));
        prop_assert_eq!(
            facts_state(&signed.announcement, facts.as_ref()),
            FactsState::Verified(record.clone())
        );

        let Ok(only_facts) = resolve_facts(&world_vk, &payload) else {
            return Err(TestCaseError::fail("resolve_facts must succeed"));
        };
        prop_assert_eq!(only_facts, Some(record));
    }

    #[test]
    fn publish_without_facts_resolves_to_none_and_absent_state(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued in 1_000_000u64..2_000_000_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_vk = world_key.verifying_key().to_bytes();
        let fields = make_fields(&world_key, node_id);

        let Ok(mut publisher) = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS) else {
            return Err(TestCaseError::fail("publisher init must succeed"));
        };
        let Ok(item) = publisher.publish(&fields, issued.saturating_mul(1_000_000)) else {
            return Err(TestCaseError::fail("publish must succeed"));
        };
        let payload = item.to_relay_payload();
        let Ok((signed, facts)) = resolve_with_facts(&world_vk, &payload, issued.saturating_add(60)) else {
            return Err(TestCaseError::fail("resolve_with_facts without facts must succeed"));
        };
        prop_assert_eq!(facts, None);
        prop_assert_eq!(facts_state(&signed.announcement, None), FactsState::Absent);
    }

    #[test]
    fn wrong_world_key_or_corrupted_signature_is_refused(
        world_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued in 1_000_000u64..2_000_000_000u64,
        flip_pos in 0usize..64usize,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_vk = world_key.verifying_key().to_bytes();
        let wrong_vk = SigningKey::from_bytes(&wrong_seed).verifying_key().to_bytes();
        let op_key = SigningKey::from_bytes(&op_seed);
        let fields = make_fields(&world_key, node_id);
        let record = make_facts(&op_key, 1, issued);

        let Ok(mut publisher) = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS) else {
            return Err(TestCaseError::fail("publisher init must succeed"));
        };
        let Ok(item) = publisher.publish_with_facts(&fields, &record, issued.saturating_mul(1_000_000)) else {
            return Err(TestCaseError::fail("publish_with_facts must succeed"));
        };
        let payload = item.to_relay_payload();

        if wrong_vk != world_vk {
            prop_assert!(resolve_facts(&wrong_vk, &payload).is_err());
            prop_assert!(resolve_with_facts(&wrong_vk, &payload, issued.saturating_add(60)).is_err());
        }

        let mut corrupted = payload;
        if let Some(byte) = corrupted.get_mut(flip_pos) {
            *byte ^= 0x01;
        }
        prop_assert!(resolve_facts(&world_vk, &corrupted).is_err());
        prop_assert!(resolve_with_facts(&world_vk, &corrupted, issued.saturating_add(60)).is_err());
    }
}
