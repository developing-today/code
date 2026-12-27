#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::world_facts_pkarr`] (Run 117).
//!
//! Covers `Publisher::publish_with_facts` -> `resolve_with_facts` round-trips and
//! `discovery_join::facts_state` verification across arbitrary keys/metadata, absent-facts
//! packets, wrong-world-key and tampered-facts-signature rejection, duplicate `_idf` TXT
//! record refusal, and mismatched pre-bound `facts_hash` non-consumption semantics.
//!
//! Refs #18843.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{self, DEFAULT_LIFETIME_SECONDS, PkarrItem, Publisher};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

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
    operator: &SigningKey,
    world: &str,
    ruleset: &str,
    epoch: u64,
    issued_at: u64,
) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: ruleset.to_owned(),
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
    fn publish_with_facts_roundtrips_and_verifies_in_join_plan(
        world_seed in any::<[u8; 32]>(),
        other_world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z]{3,12}",
        ruleset in "[a-z0-9-]{3,12}",
        epoch in 1u64..10_000,
        issued in 1_700_000_000u64..1_800_000_000u64,
        offset in 0u64..300,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let other_sk = SigningKey::from_bytes(&other_world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let other_vk = other_sk.verifying_key().to_bytes();
        prop_assume!(world_vk != other_vk);

        let op_sk = SigningKey::from_bytes(&op_seed);
        let ann = make_announcement(&world_sk, node_seed, &world_name);
        let record = make_facts(&op_sk, &world_name, &ruleset, epoch, issued);

        let mut publisher = Publisher::new(world_sk, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &record, issued * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();

        let (signed, facts) = resolve_with_facts(&world_vk, &payload, issued + offset).unwrap();
        prop_assert_eq!(signed.announcement.facts_hash, Some(record.facts.digest_bytes()));
        prop_assert_eq!(facts.as_ref(), Some(&record));
        prop_assert!(matches!(
            facts_state(&signed.announcement, facts.as_ref()),
            FactsState::Verified(_)
        ));

        // Plain announcement resolver ignores _idf and yields the same SignedAnnouncement.
        let plain = announcement_pkarr::resolve(&world_vk, &payload, issued + offset).unwrap();
        prop_assert_eq!(plain, signed);

        // Resolving under a different world key fails both resolve_facts and resolve_with_facts.
        prop_assert!(resolve_facts(&other_vk, &payload).is_err());
        prop_assert!(resolve_with_facts(&other_vk, &payload, issued + offset).is_err());
    }

    #[test]
    fn packet_without_facts_resolves_none_and_absent_state(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z]{3,12}",
        issued in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let ann = make_announcement(&world_sk, node_seed, &world_name);

        let mut publisher = Publisher::new(world_sk, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher.publish(&ann, issued * 1_000_000).unwrap();
        let payload = item.to_relay_payload();

        prop_assert!(facts_records(&item.dns_packet, &world_vk).unwrap().is_empty());
        let (signed, facts) = resolve_with_facts(&world_vk, &payload, issued + 30).unwrap();
        prop_assert_eq!(facts, None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));
    }

    #[test]
    fn forged_facts_signature_and_duplicate_idf_records_are_rejected(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        sig_byte_idx in 0usize..64,
        issued in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let op_sk = SigningKey::from_bytes(&op_seed);
        let ann = make_announcement(&world_sk, node_seed, "harbor");
        let record = make_facts(&op_sk, "harbor", "rules", 1, issued);

        let mut publisher = Publisher::new(world_sk.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &record, issued * 1_000_000)
            .unwrap();
        let ann_bytes = announcement_pkarr::resolve(&world_vk, &item.to_relay_payload(), issued)
            .unwrap()
            .to_bytes()
            .unwrap();

        // 1. Corrupted facts signature inside a validly signed world packet is refused.
        let mut forged = record.clone();
        forged.signature[sig_byte_idx] ^= 0x01;
        let forged_pkt = announcement_pkarr::txt_packet_multi(
            &world_vk,
            &[
                (announcement_pkarr::RECORD_LABEL, ann_bytes.as_slice()),
                (FACTS_RECORD_LABEL, forged.to_bytes().as_slice()),
            ],
        )
        .unwrap();
        let forged_item = PkarrItem::sign_packet(&world_sk, item.timestamp_us, forged_pkt).unwrap();
        prop_assert!(resolve_facts(&world_vk, &forged_item.to_relay_payload()).is_err());

        // 2. Duplicate _idf TXT records in one packet are refused.
        let valid_bytes = record.to_bytes();
        let dup_pkt = announcement_pkarr::txt_packet_multi(
            &world_vk,
            &[
                (announcement_pkarr::RECORD_LABEL, ann_bytes.as_slice()),
                (FACTS_RECORD_LABEL, valid_bytes.as_slice()),
                (FACTS_RECORD_LABEL, valid_bytes.as_slice()),
            ],
        )
        .unwrap();
        let dup_item = PkarrItem::sign_packet(&world_sk, item.timestamp_us, dup_pkt).unwrap();
        prop_assert!(resolve_facts(&world_vk, &dup_item.to_relay_payload()).is_err());
    }

    #[test]
    fn mismatched_prebound_facts_hash_refuses_without_consuming_timestamp(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        bad_hash in any::<[u8; 32]>(),
        issued in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let op_sk = SigningKey::from_bytes(&op_seed);
        let record = make_facts(&op_sk, "harbor", "rules", 1, issued);
        prop_assume!(bad_hash != record.facts.digest_bytes());

        let mut ann = make_announcement(&world_sk, node_seed, "harbor");
        ann.facts_hash = Some(bad_hash);

        let mut publisher = Publisher::new(world_sk, DEFAULT_LIFETIME_SECONDS).unwrap();
        prop_assert!(publisher.publish_with_facts(&ann, &record, issued * 1_000_000).is_err());

        // Clearing the mismatched hash lets the same timestamp succeed.
        ann.facts_hash = None;
        let ok = publisher
            .publish_with_facts(&ann, &record, issued * 1_000_000)
            .unwrap();
        prop_assert_eq!(ok.timestamp_us, issued * 1_000_000);
    }
}
