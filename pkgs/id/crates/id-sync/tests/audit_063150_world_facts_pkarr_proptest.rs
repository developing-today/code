//! Property-based tests for `world_facts_pkarr` pre-join world facts transport,
//! signature verification, absent/verified states, and duplicate/tampered record rejection.
//!
//! Run 170 audit batch (`id-sync-audit-063150-world-facts-pkarr-v1`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    self, DEFAULT_LIFETIME_SECONDS, PkarrItem, Publisher, RECORD_LABEL,
};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

fn make_announcement(
    world_key: &SigningKey,
    node_key: &SigningKey,
    name: &str,
) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node_key.verifying_key().to_bytes(),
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
    fn prop_publish_with_facts_roundtrips_and_verifies(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{1,10}",
        ruleset in "[a-z][a-z0-9-]{1,10}",
        epoch in 1u64..10_000,
        issued in 1_700_000_000u64..1_800_000_000,
        dt in 0u64..3_600,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world = world_key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);
        let operator = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(&world_key, &node_key, &world_name);
        let record = make_facts(&operator, &world_name, &ruleset, epoch, issued);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &record, issued * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();

        let raw_records = facts_records(&item.dns_packet, &world).unwrap();
        prop_assert_eq!(raw_records.len(), 1);

        let (signed, facts) = resolve_with_facts(&world, &payload, issued + dt).unwrap();
        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        let resolved_facts = facts.unwrap();
        prop_assert_eq!(&resolved_facts, &record);
        prop_assert!(matches!(
            facts_state(&signed.announcement, Some(&resolved_facts)),
            FactsState::Verified(_)
        ));
        prop_assert_eq!(
            announcement_pkarr::resolve(&world, &payload, issued + dt).unwrap(),
            signed
        );
    }

    #[test]
    fn prop_publish_without_facts_resolves_absent(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{1,10}",
        issued in 1_700_000_000u64..1_800_000_000,
        dt in 0u64..3_600,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world = world_key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);
        let ann = make_announcement(&world_key, &node_key, &world_name);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher.publish(&ann, issued * 1_000_000).unwrap();
        let payload = item.to_relay_payload();

        prop_assert!(facts_records(&item.dns_packet, &world).unwrap().is_empty());
        prop_assert_eq!(resolve_facts(&world, &payload).unwrap(), None);

        let (signed, facts) = resolve_with_facts(&world, &payload, issued + dt).unwrap();
        prop_assert_eq!(facts, None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));
    }

    #[test]
    fn prop_forged_facts_signature_rejected(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        flip_idx in 0usize..64,
        flip_mask in 1u8..=255,
        issued in 1_700_000_000u64..1_800_000_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world = world_key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);
        let operator = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(&world_key, &node_key, "harbor");
        let record = make_facts(&operator, "harbor", "rules", 1, issued);

        let mut publisher = Publisher::new(world_key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &record, issued * 1_000_000)
            .unwrap();
        let ann_bytes = announcement_pkarr::resolve(&world, &item.to_relay_payload(), issued + 60)
            .unwrap()
            .to_bytes()
            .unwrap();

        let mut forged = record;
        forged.signature[flip_idx] ^= flip_mask;

        let packet = announcement_pkarr::txt_packet_multi(
            &world,
            &[
                (RECORD_LABEL, ann_bytes.as_slice()),
                (FACTS_RECORD_LABEL, forged.to_bytes().as_slice()),
            ],
        )
        .unwrap();
        let tampered = PkarrItem::sign_packet(&world_key, item.timestamp_us, packet).unwrap();
        let tampered_payload = tampered.to_relay_payload();

        prop_assert!(resolve_facts(&world, &tampered_payload).is_err());
        prop_assert!(resolve_with_facts(&world, &tampered_payload, issued + 60).is_err());
    }

    #[test]
    fn prop_multiple_facts_records_in_packet_rejected(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        issued in 1_700_000_000u64..1_800_000_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world = world_key.verifying_key().to_bytes();
        let operator = SigningKey::from_bytes(&op_seed);
        let record = make_facts(&operator, "w", "r", 1, issued);
        let body = record.to_bytes();

        let packet = announcement_pkarr::txt_packet_multi(
            &world,
            &[
                (FACTS_RECORD_LABEL, body.as_slice()),
                (FACTS_RECORD_LABEL, body.as_slice()),
            ],
        )
        .unwrap();
        let item = PkarrItem::sign_packet(&world_key, issued * 1_000_000, packet).unwrap();

        prop_assert_eq!(facts_records(&item.dns_packet, &world).unwrap().len(), 2);
        prop_assert!(resolve_facts(&world, &item.to_relay_payload()).is_err());
    }

    #[test]
    fn prop_wrong_world_key_and_mismatched_hash_refused(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        bad_hash in any::<[u8; 32]>(),
        issued in 1_700_000_000u64..1_800_000_000,
    ) {
        prop_assume!(world_seed != other_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let other_world = other_key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);
        let operator = SigningKey::from_bytes(&op_seed);

        let record = make_facts(&operator, "harbor", "rules", 1, issued);
        prop_assume!(bad_hash != record.facts.digest_bytes());

        let mut bad_ann = make_announcement(&world_key, &node_key, "harbor");
        bad_ann.facts_hash = Some(bad_hash);

        let mut publisher = Publisher::new(world_key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        prop_assert!(
            publisher
                .publish_with_facts(&bad_ann, &record, issued * 1_000_000)
                .is_err()
        );

        // Failed publish must not consume the sequence or block the same timestamp
        let good_ann = make_announcement(&world_key, &node_key, "harbor");
        let item = publisher
            .publish_with_facts(&good_ann, &record, issued * 1_000_000)
            .unwrap();
        prop_assert_eq!(item.timestamp_us, issued * 1_000_000);

        // Resolving under a different world key must fail pkarr signature check
        prop_assert!(resolve_facts(&other_world, &item.to_relay_payload()).is_err());
    }
}
