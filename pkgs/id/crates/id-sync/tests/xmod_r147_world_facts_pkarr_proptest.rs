//! Property-based tests for `id_sync::world_facts_pkarr` (#18843, #4406).

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{facts_records, resolve_facts, resolve_with_facts};
use proptest::prelude::*;

fn make_fields(world_key: &SigningKey, node_key: &SigningKey, world_name: &str) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: world_name.to_owned(),
        description: "a quiet test world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node_key.verifying_key().to_bytes(),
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

fn make_facts(
    operator: &SigningKey,
    world_name: &str,
    epoch: u64,
    issued: u64,
) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: issued,
            expires_at: None,
        },
        operator,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn proptest_publish_with_facts_and_resolve_with_facts_roundtrip(
        world_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_suffix in "[a-z0-9]{1,10}",
        epoch in 1u64..=10_000u64,
        issued in 1_000_000u64..=1_900_000_000u64,
        offset in 0u64..=600u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let operator_key = SigningKey::from_bytes(&operator_seed);
        let node_key = SigningKey::from_bytes(&node_seed);
        let world_name = format!("w-{world_suffix}");

        let fields = make_fields(&world_key, &node_key, &world_name);
        let record = make_facts(&operator_key, &world_name, epoch, issued);

        let Ok(mut publisher) = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS) else {
            prop_assert!(false, "Publisher::new must succeed");
            return Ok(());
        };
        let Ok(item) = publisher.publish_with_facts(
            &fields,
            &record,
            issued.saturating_mul(1_000_000),
        ) else {
            prop_assert!(false, "publish_with_facts must succeed");
            return Ok(());
        };

        let payload = item.to_relay_payload();
        let Ok((signed, maybe_facts)) =
            resolve_with_facts(&world_id, &payload, issued.saturating_add(offset))
        else {
            prop_assert!(false, "resolve_with_facts must succeed within lifetime");
            return Ok(());
        };

        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        let Some(facts) = maybe_facts else {
            prop_assert!(false, "published facts record must resolve");
            return Ok(());
        };
        prop_assert_eq!(&facts, &record);
        prop_assert!(facts_state(&signed.announcement, Some(&facts)).is_verified());
    }

    #[test]
    fn proptest_resolve_facts_rejects_wrong_world_key_and_tampered_payload(
        world_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        flip_pos in any::<usize>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let wrong_id = SigningKey::from_bytes(&wrong_seed).verifying_key().to_bytes();
        let operator_key = SigningKey::from_bytes(&operator_seed);
        let node_key = SigningKey::from_bytes(&node_seed);

        let issued = 1_763_500_000u64;
        let fields = make_fields(&world_key, &node_key, "harbor");
        let record = make_facts(&operator_key, "harbor", 1, issued);

        let Ok(mut publisher) = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS) else {
            prop_assert!(false, "Publisher::new must succeed");
            return Ok(());
        };
        let Ok(item) = publisher.publish_with_facts(&fields, &record, issued * 1_000_000) else {
            prop_assert!(false, "publish_with_facts must succeed");
            return Ok(());
        };
        let payload = item.to_relay_payload();

        if wrong_id != world_id {
            prop_assert!(resolve_facts(&wrong_id, &payload).is_err());
        }

        if !payload.is_empty() {
            let mut tampered = payload;
            let idx = flip_pos % tampered.len();
            tampered[idx] ^= flip_mask;
            prop_assert!(resolve_facts(&world_id, &tampered).is_err());
        }
    }

    #[test]
    fn proptest_publish_without_facts_resolves_absent_and_noise_never_panics(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        issued in 1_000_000u64..=1_900_000_000u64,
        noise in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);

        // Arbitrary malformed payloads and DNS packets must never panic.
        let _ = resolve_facts(&world_id, &noise);
        let _ = facts_records(&noise, &world_id);

        let fields = make_fields(&world_key, &node_key, "harbor-plain");
        let Ok(mut publisher) = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS) else {
            prop_assert!(false, "Publisher::new must succeed");
            return Ok(());
        };
        let Ok(item) = publisher.publish(&fields, issued.saturating_mul(1_000_000)) else {
            prop_assert!(false, "Publisher::publish must succeed");
            return Ok(());
        };
        let payload = item.to_relay_payload();
        let Ok((signed, maybe_facts)) =
            resolve_with_facts(&world_id, &payload, issued.saturating_add(30))
        else {
            prop_assert!(false, "resolve_with_facts must succeed for plain announcement");
            return Ok(());
        };
        prop_assert_eq!(signed.announcement.facts_hash, None);
        prop_assert_eq!(maybe_facts, None);
        prop_assert_eq!(facts_state(&signed.announcement, None), FactsState::Absent);
    }
}
