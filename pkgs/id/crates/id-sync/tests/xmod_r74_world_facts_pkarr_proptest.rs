//! Property-based audit suite for `id_sync::world_facts_pkarr` (Run 74, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    self, DEFAULT_LIFETIME_SECONDS, PkarrItem, Publisher, RECORD_LABEL, txt_packet_multi,
};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

const ISSUED: u64 = 1_763_500_000;

fn base_announcement(world_key: &SigningKey, node_id: [u8; 32]) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: "quiet world".to_owned(),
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

fn make_facts(op_seed: [u8; 32], epoch: u64, world_name: &str) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&op_seed);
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
            issued_at: ISSUED,
            expires_at: None,
        },
        &operator,
    )
}

proptest! {
    /// Publishing a world with signed facts round-trips through `resolve_with_facts`,
    /// binds `announcement.facts_hash`, verifies via `facts_state`, and remains readable
    /// by plain `announcement_pkarr::resolve`.
    #[test]
    fn publish_with_facts_round_trips_and_verifies_end_to_end(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in 1_u64..=10_000_u64,
        world_name in "[a-z][a-z0-9-]{1,12}",
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();
        let record = make_facts(op_seed, epoch, &world_name);
        let fields = base_announcement(&key, node_id);

        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&fields, &record, ISSUED * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();

        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");
        let raw_records = facts_records(&item.dns_packet, &world_id).unwrap();
        prop_assert_eq!(raw_records.len(), 1);
        prop_assert_eq!(&raw_records[0], &record.to_bytes());

        let (signed, facts) = resolve_with_facts(&world_id, &payload, ISSUED + 60).unwrap();
        prop_assert_eq!(signed.announcement.facts_hash, Some(record.facts.digest_bytes()));
        let resolved_facts = facts.unwrap();
        prop_assert_eq!(resolved_facts.clone(), record);
        prop_assert!(matches!(
            facts_state(&signed.announcement, Some(&resolved_facts)),
            FactsState::Verified(_)
        ));
        prop_assert_eq!(
            announcement_pkarr::resolve(&world_id, &payload, ISSUED + 60).unwrap(),
            signed
        );
    }

    /// Packets published without facts resolve to `Ok((signed, None))`, and verifying
    /// under a wrong world key or after flipping any payload byte fails closed.
    #[test]
    fn absent_facts_and_tampered_or_wrong_key_payloads_behave_fail_closed(
        world_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        flip_idx in 0_usize..64_usize,
    ) {
        prop_assume!(world_seed != wrong_seed);
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();
        let wrong_id = SigningKey::from_bytes(&wrong_seed).verifying_key().to_bytes();
        let fields = base_announcement(&key, node_id);

        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher.publish(&fields, ISSUED * 1_000_000).unwrap();
        let payload = item.to_relay_payload();

        let (signed, facts) = resolve_with_facts(&world_id, &payload, ISSUED + 60).unwrap();
        prop_assert_eq!(facts, None);
        prop_assert_eq!(facts_state(&signed.announcement, None), FactsState::Absent);

        // Wrong world key is refused.
        prop_assert!(resolve_facts(&wrong_id, &payload).is_err());

        // Single-byte tamper in payload signature/header is refused.
        let mut tampered = payload;
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;
        prop_assert!(resolve_facts(&world_id, &tampered).is_err());
    }

    /// Forged operator signatures and duplicate `_idf` records in an otherwise valid
    /// world-signed pkarr packet are both refused by `resolve_facts`.
    #[test]
    fn forged_facts_signature_and_duplicate_idf_records_are_refused(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        sig_byte_idx in 0_usize..64_usize,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();
        let record = make_facts(op_seed, 1, "harbor");
        let fields = base_announcement(&key, node_id);

        let mut publisher = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&fields, &record, ISSUED * 1_000_000)
            .unwrap();
        let ann_bytes = announcement_pkarr::resolve(&world_id, &item.to_relay_payload(), ISSUED + 60)
            .unwrap()
            .to_bytes()
            .unwrap();

        // 1. Forged operator signature inside freshly world-signed packet.
        let mut forged = record.clone();
        forged.signature[sig_byte_idx] ^= 0x80;
        let forged_pkt = txt_packet_multi(
            &world_id,
            &[
                (RECORD_LABEL, ann_bytes.as_slice()),
                (FACTS_RECORD_LABEL, forged.to_bytes().as_slice()),
            ],
        )
        .unwrap();
        let forged_item = PkarrItem::sign_packet(&key, item.timestamp_us, forged_pkt).unwrap();
        prop_assert!(resolve_facts(&world_id, &forged_item.to_relay_payload()).is_err());

        // 2. Duplicate `_idf` records inside a valid world-signed packet are refused.
        let valid_bytes = record.to_bytes();
        let dup_pkt = txt_packet_multi(
            &world_id,
            &[
                (FACTS_RECORD_LABEL, valid_bytes.as_slice()),
                (FACTS_RECORD_LABEL, valid_bytes.as_slice()),
            ],
        )
        .unwrap();
        let dup_item = PkarrItem::sign_packet(&key, item.timestamp_us, dup_pkt).unwrap();
        prop_assert!(resolve_facts(&world_id, &dup_item.to_relay_payload()).is_err());
    }
}
