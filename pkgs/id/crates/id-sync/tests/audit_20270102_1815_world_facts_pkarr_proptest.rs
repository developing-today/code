//! Property-based tests for `id_sync::world_facts_pkarr`.
//!
//! Covers `FACTS_RECORD_LABEL`, `publish_with_facts` / `resolve_with_facts`
//! round-trip and `FactsState::Verified` / `Absent` alignment, wrong-key and
//! tampered-payload refusal, and arbitrary garbage payload rejection.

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

const ISSUED: u64 = 1_763_500_000;

fn build_announcement(world_key: &SigningKey, node_seed: [u8; 32], name: &str) -> Announcement {
    let node = SigningKey::from_bytes(&node_seed);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "property test world".to_owned(),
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

fn build_facts(
    op_seed: [u8; 32],
    world_name: &str,
    ruleset: &str,
    epoch: u64,
) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&op_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: ruleset.to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: ISSUED,
            expires_at: None,
        },
        &operator,
    )
}

#[test]
fn facts_record_label_is_idf() {
    assert_eq!(FACTS_RECORD_LABEL, "_idf");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn publish_with_facts_roundtrips_and_verifies(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        epoch in 1u64..10_000,
        world_name in "[a-z][a-z0-9-]{1,12}",
        ruleset in "[a-z][a-z0-9-]{1,12}",
        skew in 0u64..300,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_bytes = key.verifying_key().to_bytes();
        let announcement = build_announcement(&key, node_seed, &world_name);
        let record = build_facts(op_seed, &world_name, &ruleset, epoch);

        let Ok(mut publisher) = Publisher::new(key, DEFAULT_LIFETIME_SECONDS) else {
            prop_assert!(false, "Publisher::new failed");
            return Ok(());
        };
        let Ok(item) = publisher.publish_with_facts(&announcement, &record, ISSUED * 1_000_000) else {
            prop_assert!(false, "publish_with_facts failed");
            return Ok(());
        };

        let payload = item.to_relay_payload();
        let Ok((signed, facts)) = resolve_with_facts(&world_bytes, &payload, ISSUED + skew) else {
            prop_assert!(false, "resolve_with_facts failed");
            return Ok(());
        };

        prop_assert_eq!(signed.announcement.facts_hash, Some(record.facts.digest_bytes()));
        prop_assert_eq!(facts.as_ref(), Some(&record));
        prop_assert!(matches!(
            facts_state(&signed.announcement, facts.as_ref()),
            FactsState::Verified(_)
        ));
    }

    #[test]
    fn publish_without_facts_resolves_absent(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{1,12}",
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_bytes = key.verifying_key().to_bytes();
        let announcement = build_announcement(&key, node_seed, &world_name);

        let Ok(mut publisher) = Publisher::new(key, DEFAULT_LIFETIME_SECONDS) else {
            prop_assert!(false, "Publisher::new failed");
            return Ok(());
        };
        let Ok(item) = publisher.publish(&announcement, ISSUED * 1_000_000) else {
            prop_assert!(false, "publish failed");
            return Ok(());
        };

        let Ok((signed, facts)) = resolve_with_facts(&world_bytes, &item.to_relay_payload(), ISSUED + 30) else {
            prop_assert!(false, "resolve_with_facts failed");
            return Ok(());
        };

        prop_assert_eq!(facts, None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));
    }

    #[test]
    fn resolve_facts_refuses_wrong_world_key_and_bit_flips(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        flip_idx in 0usize..128,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let world_bytes = key.verifying_key().to_bytes();
        let other_bytes = other.verifying_key().to_bytes();
        prop_assume!(world_bytes != other_bytes);

        let announcement = build_announcement(&key, node_seed, "harbor");
        let record = build_facts(op_seed, "harbor", "rules", 1);

        let Ok(mut publisher) = Publisher::new(key, DEFAULT_LIFETIME_SECONDS) else {
            prop_assert!(false, "Publisher::new failed");
            return Ok(());
        };
        let Ok(item) = publisher.publish_with_facts(&announcement, &record, ISSUED * 1_000_000) else {
            prop_assert!(false, "publish_with_facts failed");
            return Ok(());
        };

        let payload = item.to_relay_payload();
        prop_assert!(resolve_facts(&other_bytes, &payload).is_err());

        let mut corrupted = payload;
        if let Some(len) = corrupted.len().checked_sub(1) {
            let idx = flip_idx % (len + 1);
            if let Some(slot) = corrupted.get_mut(idx) {
                *slot ^= flip_mask;
            }
            prop_assert!(resolve_facts(&world_bytes, &corrupted).is_err());
        }
    }

    #[test]
    fn resolve_facts_rejects_arbitrary_garbage_payloads(
        world_key in any::<[u8; 32]>(),
        garbage in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        prop_assert!(resolve_facts(&world_key, &garbage).is_err());
    }
}
