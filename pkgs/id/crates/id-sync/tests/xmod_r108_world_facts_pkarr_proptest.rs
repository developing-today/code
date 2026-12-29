//! Property-based tests for `id_sync::world_facts_pkarr` (Run 108).
//!
//! Covers `Publisher::publish_with_facts` -> `resolve_with_facts` round-trip
//! and `FactsState::Verified` binding, plain-announcement `Ok(None)` absent
//! resolution, and rejection of wrong world keys and tampered relay payloads.
//!
//! Refs #4406, #18843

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

const ISSUED: u64 = 1_763_700_000;

fn build_announcement(world_key: &SigningKey, name: String) -> Announcement {
    // The endpoint node key must differ from the world key (Publisher
    // refuses a packet whose endpoint node_id is the world key), so
    // derive the node id from the world key with a flipped first byte
    // instead of a fixed seed that can collide with the world seed.
    let mut node_id = world_key.verifying_key().to_bytes();
    node_id[0] ^= 0xFF;
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name,
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["sync".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

fn build_facts(
    operator_seed: u8,
    world_name: String,
    ruleset: String,
    epoch: u64,
) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&[operator_seed; 32]);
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
            issued_at: ISSUED,
            expires_at: None,
        },
        &operator,
    )
}

proptest! {
    /// Publishing an announcement with signed world facts round-trips through
    /// `resolve_with_facts`, binds `facts_hash`, and verifies via `facts_state`.
    #[test]
    fn prop_publish_with_facts_roundtrip_and_verified_state(
        world_seed in 1_u8..=250,
        operator_seed in 1_u8..=250,
        world_name in "[a-z][a-z0-9-]{1,16}",
        ruleset in "[a-z][a-z0-9-]{1,16}",
        epoch in 1_u64..=1_000,
        elapsed in 0_u64..=300,
    ) {
        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");
        let world_key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_id = world_key.verifying_key().to_bytes();
        let ann = build_announcement(&world_key, world_name.clone());
        let record = build_facts(operator_seed, world_name, ruleset, epoch);

        let Ok(mut publisher) = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS) else {
            return Err(TestCaseError::fail("Publisher::new failed"));
        };
        let Ok(item) = publisher.publish_with_facts(&ann, &record, ISSUED * 1_000_000) else {
            return Err(TestCaseError::fail("publish_with_facts failed"));
        };
        let payload = item.to_relay_payload();

        let Ok((signed, facts)) = resolve_with_facts(&world_id, &payload, ISSUED + elapsed) else {
            return Err(TestCaseError::fail("resolve_with_facts failed"));
        };
        prop_assert_eq!(signed.announcement.facts_hash, Some(record.facts.digest_bytes()));
        prop_assert_eq!(facts.as_ref(), Some(&record));
        prop_assert!(matches!(
            facts_state(&signed.announcement, facts.as_ref()),
            FactsState::Verified(_)
        ));
    }

    /// A plain announcement packet published without world facts resolves to
    /// `Ok(None)` in `resolve_with_facts` and renders `FactsState::Absent`.
    #[test]
    fn prop_publish_without_facts_resolves_absent(
        world_seed in 1_u8..=250,
        world_name in "[a-z][a-z0-9-]{1,16}",
        elapsed in 0_u64..=300,
    ) {
        let world_key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_id = world_key.verifying_key().to_bytes();
        let ann = build_announcement(&world_key, world_name);

        let Ok(mut publisher) = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS) else {
            return Err(TestCaseError::fail("Publisher::new failed"));
        };
        let Ok(item) = publisher.publish(&ann, ISSUED * 1_000_000) else {
            return Err(TestCaseError::fail("Publisher::publish failed"));
        };
        let payload = item.to_relay_payload();

        let Ok((signed, facts)) = resolve_with_facts(&world_id, &payload, ISSUED + elapsed) else {
            return Err(TestCaseError::fail("resolve_with_facts failed on plain packet"));
        };
        prop_assert!(facts.is_none());
        prop_assert_eq!(signed.announcement.facts_hash, None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));
    }

    /// `resolve_facts` rejects mismatched world keys and single-bit payload
    /// tampering deterministically.
    #[test]
    fn prop_resolve_facts_rejects_wrong_key_and_tampering(
        world_seed in 1_u8..=250,
        other_seed in 1_u8..=250,
        flip_idx in 0_usize..128,
        flip_mask in 1_u8..=255,
    ) {
        prop_assume!(world_seed != other_seed);
        let world_key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_id = world_key.verifying_key().to_bytes();
        let wrong_id = SigningKey::from_bytes(&[other_seed; 32])
            .verifying_key()
            .to_bytes();
        let ann = build_announcement(&world_key, "harbor".to_owned());
        let record = build_facts(11, "harbor".to_owned(), "rules".to_owned(), 1);

        let Ok(mut publisher) = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS) else {
            return Err(TestCaseError::fail("Publisher::new failed"));
        };
        let Ok(item) = publisher.publish_with_facts(&ann, &record, ISSUED * 1_000_000) else {
            return Err(TestCaseError::fail("publish_with_facts failed"));
        };
        let mut payload = item.to_relay_payload();

        prop_assert!(resolve_facts(&wrong_id, &payload).is_err());

        if !payload.is_empty() {
            let idx = flip_idx % payload.len();
            payload[idx] ^= flip_mask;
            prop_assert!(resolve_facts(&world_id, &payload).is_err());
        }
    }
}
