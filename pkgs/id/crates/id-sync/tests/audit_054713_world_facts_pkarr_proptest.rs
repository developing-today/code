//! Property-based audit suite for `id-sync::world_facts_pkarr` (#18843, #4406).
//!
//! Covers sibling `_idf` TXT publication and `resolve_with_facts` round-trips,
//! absent-facts handling, mismatched `facts_hash` refusal without consuming
//! publisher sequence, forged operator signature / wrong world key refusal,
//! and duplicate `_idf` TXT record rejection (Refs #18843, #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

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

fn make_announcement(world_key: &SigningKey, node_key: &SigningKey, name: &str) -> Announcement {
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
    fn prop_publish_with_facts_resolves_and_verifies_join_facts_state(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{0,12}",
        epoch in 1_u64..10_000,
        issued_s in 1_700_000_000_u64..1_800_000_000,
        offset_s in 0_u64..300,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_key = SigningKey::from_bytes(&node_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let ann = make_announcement(&world_key, &node_key, &world_name);
        let record = make_facts(&op_key, &world_name, epoch, issued_s);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS)
            .expect("publisher creation succeeds");
        let item = publisher
            .publish_with_facts(&ann, &record, issued_s * 1_000_000)
            .expect("publish_with_facts succeeds");
        let payload = item.to_relay_payload();

        let now = issued_s + offset_s;
        let (signed, facts) = resolve_with_facts(&world_id, &payload, now)
            .expect("resolve_with_facts succeeds");
        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        let resolved_facts = facts.expect("facts record must be present");
        prop_assert_eq!(&resolved_facts, &record);
        prop_assert!(matches!(
            facts_state(&signed.announcement, Some(&resolved_facts)),
            FactsState::Verified(_)
        ));
        let plain = announcement_pkarr::resolve(&world_id, &payload, now)
            .expect("plain announcement resolve succeeds");
        prop_assert_eq!(plain, signed);
    }

    #[test]
    fn prop_publish_without_facts_resolves_to_absent(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{0,12}",
        issued_s in 1_700_000_000_u64..1_800_000_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_key = SigningKey::from_bytes(&node_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let ann = make_announcement(&world_key, &node_key, &world_name);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS)
            .expect("publisher creation succeeds");
        let item = publisher
            .publish(&ann, issued_s * 1_000_000)
            .expect("plain publish succeeds");
        let raw_facts = facts_records(&item.dns_packet, &world_id)
            .expect("facts_records parses valid packet");
        prop_assert!(raw_facts.is_empty());

        let (signed, facts) = resolve_with_facts(&world_id, &item.to_relay_payload(), issued_s + 10)
            .expect("resolve_with_facts succeeds");
        prop_assert_eq!(facts, None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));
    }

    #[test]
    fn prop_mismatched_facts_hash_refused_without_consuming_sequence(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=255,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_key = SigningKey::from_bytes(&node_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let issued_s = 1_763_500_000_u64;

        let record = make_facts(&op_key, "harbor", 1, issued_s);
        let mut wrong_hash = record.facts.digest_bytes();
        wrong_hash[flip_idx] ^= flip_mask;

        let mut bad_ann = make_announcement(&world_key, &node_key, "harbor");
        bad_ann.facts_hash = Some(wrong_hash);

        let mut publisher = Publisher::new(world_key.clone(), DEFAULT_LIFETIME_SECONDS)
            .expect("publisher creation succeeds");
        prop_assert!(
            publisher
                .publish_with_facts(&bad_ann, &record, issued_s * 1_000_000)
                .is_err()
        );

        // Failed publish must not advance timestamp/sequence.
        let good_ann = make_announcement(&world_key, &node_key, "harbor");
        let item = publisher
            .publish_with_facts(&good_ann, &record, issued_s * 1_000_000)
            .expect("subsequent publish at same timestamp must succeed");
        prop_assert_eq!(item.timestamp_us, issued_s * 1_000_000);
    }

    #[test]
    fn prop_forged_facts_signature_and_wrong_world_key_refused(
        world_seed in any::<[u8; 32]>(),
        other_world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        sig_idx in 0_usize..64,
        flip_mask in 1_u8..=255,
    ) {
        prop_assume!(world_seed != other_world_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let other_world_key = SigningKey::from_bytes(&other_world_seed);
        let node_key = SigningKey::from_bytes(&node_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let other_world_id = other_world_key.verifying_key().to_bytes();
        let issued_s = 1_763_500_000_u64;

        let ann = make_announcement(&world_key, &node_key, "harbor");
        let record = make_facts(&op_key, "harbor", 1, issued_s);
        let mut publisher = Publisher::new(world_key.clone(), DEFAULT_LIFETIME_SECONDS)
            .expect("publisher creation succeeds");
        let item = publisher
            .publish_with_facts(&ann, &record, issued_s * 1_000_000)
            .expect("publish_with_facts succeeds");

        // Resolving a valid packet under a different world key must fail.
        prop_assert!(resolve_facts(&other_world_id, &item.to_relay_payload()).is_err());

        // Re-signing a packet with a forged operator signature must still fail.
        let mut forged = record;
        forged.signature[sig_idx] ^= flip_mask;
        let ann_bytes = announcement_pkarr::resolve(&world_id, &item.to_relay_payload(), issued_s + 10)
            .expect("valid announcement resolves")
            .to_bytes()
            .expect("announcement encodes");
        let packet = announcement_pkarr::txt_packet_multi(
            &world_id,
            &[
                (announcement_pkarr::RECORD_LABEL, ann_bytes.as_slice()),
                (FACTS_RECORD_LABEL, forged.to_bytes().as_slice()),
            ],
        )
        .expect("txt_packet_multi succeeds");
        let tampered = PkarrItem::sign_packet(&world_key, item.timestamp_us, packet)
            .expect("sign_packet succeeds");
        prop_assert!(resolve_facts(&world_id, &tampered.to_relay_payload()).is_err());
        prop_assert!(resolve_with_facts(&world_id, &tampered.to_relay_payload(), issued_s + 10).is_err());
    }

    #[test]
    fn prop_duplicate_facts_records_in_packet_refused(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        epoch in 1_u64..1000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let issued_s = 1_763_500_000_u64;

        let record = make_facts(&op_key, "harbor", epoch, issued_s);
        let bytes = record.to_bytes();
        let packet = announcement_pkarr::txt_packet_multi(
            &world_id,
            &[
                (FACTS_RECORD_LABEL, bytes.as_slice()),
                (FACTS_RECORD_LABEL, bytes.as_slice()),
            ],
        )
        .expect("two _idf records fit in packet");
        let extracted = facts_records(&packet, &world_id).expect("facts_records parses packet");
        prop_assert_eq!(extracted.len(), 2);

        let item = PkarrItem::sign_packet(&world_key, issued_s * 1_000_000, packet)
            .expect("sign_packet succeeds");
        prop_assert!(resolve_facts(&world_id, &item.to_relay_payload()).is_err());
    }
}
