//! Property-based tests for `id_sync::world_facts_pkarr` (Run 181, Refs #18843).

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, PkarrItem, Publisher, RECORD_LABEL, txt_packet_multi,
};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

fn sample_announcement(world_id: [u8; 32], node_id: [u8; 32], name: &str) -> Announcement {
    Announcement {
        world_id,
        name: name.to_owned(),
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["test".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

fn sample_facts(
    operator: &SigningKey,
    world_name: &str,
    epoch: u64,
    issued_at: u64,
) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "rules-v1".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        operator,
    )
}

proptest! {
    #[test]
    fn facts_records_roundtrip_and_isolates_from_announcement_label(
        world_key in any::<[u8; 32]>(),
        ann_body in prop::collection::vec(any::<u8>(), 1..=200),
        facts_body in prop::collection::vec(any::<u8>(), 1..=200),
    ) {
        let Ok(pkt) = txt_packet_multi(
            &world_key,
            &[(RECORD_LABEL, ann_body.as_slice()), (FACTS_RECORD_LABEL, facts_body.as_slice())],
        ) else {
            return Err(TestCaseError::fail("txt_packet_multi should succeed for bounded records"));
        };
        let Ok(found) = facts_records(&pkt, &world_key) else {
            return Err(TestCaseError::fail("facts_records should parse generated packet"));
        };
        prop_assert_eq!(found, vec![facts_body]);
    }

    #[test]
    fn publish_and_resolve_with_facts_roundtrip_verified(
        world_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z0-9-]{1,12}",
        epoch in 1_u64..=10_000_u64,
        issued_sec in 1_700_000_000_u64..=1_900_000_000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let node_pub = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let operator = SigningKey::from_bytes(&operator_seed);

        let ann = sample_announcement(world_pub, node_pub, &world_name);
        let record = sample_facts(&operator, &world_name, epoch, issued_sec);

        let Ok(mut publisher) = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS) else {
            return Err(TestCaseError::fail("Publisher::new should succeed"));
        };
        let Ok(item) = publisher.publish_with_facts(&ann, &record, issued_sec * 1_000_000) else {
            return Err(TestCaseError::fail("publish_with_facts should succeed"));
        };
        let payload = item.to_relay_payload();
        let Ok((signed, resolved_facts)) = resolve_with_facts(&world_pub, &payload, issued_sec + 10) else {
            return Err(TestCaseError::fail("resolve_with_facts should succeed"));
        };

        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        prop_assert_eq!(resolved_facts.as_ref(), Some(&record));
        prop_assert!(matches!(
            facts_state(&signed.announcement, resolved_facts.as_ref()),
            FactsState::Verified(_)
        ));
    }

    #[test]
    fn resolve_with_facts_without_facts_record_returns_absent(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z0-9-]{1,12}",
        issued_sec in 1_700_000_000_u64..=1_900_000_000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let node_pub = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();

        let ann = sample_announcement(world_pub, node_pub, &world_name);
        let Ok(mut publisher) = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS) else {
            return Err(TestCaseError::fail("Publisher::new should succeed"));
        };
        let Ok(item) = publisher.publish(&ann, issued_sec * 1_000_000) else {
            return Err(TestCaseError::fail("publish should succeed"));
        };
        let Ok((signed, resolved_facts)) = resolve_with_facts(&world_pub, &item.to_relay_payload(), issued_sec + 10) else {
            return Err(TestCaseError::fail("resolve_with_facts without facts should succeed"));
        };
        prop_assert_eq!(resolved_facts, None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));
    }

    #[test]
    fn resolve_facts_rejects_forged_signature_and_duplicate_facts_records(
        world_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        sig_flip_idx in 0_usize..64_usize,
        timestamp_us in 1_000_000_u64..=1_900_000_000_000_000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let operator = SigningKey::from_bytes(&operator_seed);

        let record = sample_facts(&operator, "harbor", 1, 1_763_500_000);
        let mut forged = record.clone();
        forged.signature[sig_flip_idx] ^= 0x01;

        let Ok(forged_pkt) = txt_packet_multi(
            &world_pub,
            &[(FACTS_RECORD_LABEL, forged.to_bytes().as_slice())],
        ) else {
            return Err(TestCaseError::fail("txt_packet_multi for forged record should succeed"));
        };
        let Ok(forged_item) = PkarrItem::sign_packet(&world_key, timestamp_us, forged_pkt) else {
            return Err(TestCaseError::fail("PkarrItem::sign_packet should succeed"));
        };
        prop_assert!(resolve_facts(&world_pub, &forged_item.to_relay_payload()).is_err());

        // Two _idf records in one packet must be rejected.
        let valid_bytes = record.to_bytes();
        let Ok(dup_pkt) = txt_packet_multi(
            &world_pub,
            &[
                (FACTS_RECORD_LABEL, valid_bytes.as_slice()),
                (FACTS_RECORD_LABEL, valid_bytes.as_slice()),
            ],
        ) else {
            return Err(TestCaseError::fail("txt_packet_multi for duplicate facts should succeed"));
        };
        let Ok(dup_item) = PkarrItem::sign_packet(&world_key, timestamp_us, dup_pkt) else {
            return Err(TestCaseError::fail("PkarrItem::sign_packet for dup should succeed"));
        };
        prop_assert!(resolve_facts(&world_pub, &dup_item.to_relay_payload()).is_err());
    }
}
