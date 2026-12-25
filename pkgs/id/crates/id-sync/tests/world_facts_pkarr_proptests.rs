//! Property-based tests for `id_sync::world_facts_pkarr`.
//!
//! Covers pkarr packet round-trips with and without sibling `_idf` world facts,
//! `facts_state` verification/absence invariants, wrong-key and bit-flip
//! rejection, mismatched `facts_hash` binding refusal, forged operator
//! signatures, and announcement expiry enforcement.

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
use id_sync::world_facts_pkarr::{FACTS_RECORD_LABEL, resolve_facts, resolve_with_facts};
use proptest::prelude::*;

fn make_announcement(
    world_key: &SigningKey,
    node_key: &SigningKey,
    world_name: &str,
) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: world_name.to_owned(),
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
    ruleset: &str,
    epoch: u64,
    caps: Vec<String>,
    issued_at: u64,
) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: ruleset.to_owned(),
            exercised_capabilities: caps,
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        operator,
    )
}

#[test]
fn facts_record_label_is_idf() {
    assert_eq!(FACTS_RECORD_LABEL, "_idf");
}

proptest! {
    #[test]
    fn publish_with_facts_round_trips_and_verifies(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z0-9-]{1,20}",
        ruleset in "[a-z0-9-]{1,20}",
        epoch in any::<u64>(),
        caps in prop::collection::vec("[a-z]{1,6}\\.[a-z]{1,6}", 0..=3),
        issued_at in 1_000_000u64..=4_000_000_000u64,
        delta in 0u64..DEFAULT_LIFETIME_SECONDS,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);
        let operator = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(&world_key, &node_key, &world_name);
        let record = make_facts(&operator, &world_name, &ruleset, epoch, caps, issued_at);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &record, issued_at * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();
        let now = issued_at + delta;

        let (signed, facts) = resolve_with_facts(&world_id, &payload, now).unwrap();
        prop_assert_eq!(signed.announcement.facts_hash, Some(record.facts.digest_bytes()));
        let resolved_facts = facts.unwrap();
        prop_assert_eq!(&resolved_facts, &record);
        prop_assert!(matches!(
            facts_state(&signed.announcement, Some(&resolved_facts)),
            FactsState::Verified(_)
        ));

        // Standalone facts resolver and plain announcement resolver agree.
        prop_assert_eq!(resolve_facts(&world_id, &payload).unwrap(), Some(record));
        prop_assert_eq!(
            announcement_pkarr::resolve(&world_id, &payload, now).unwrap(),
            signed
        );
    }

    #[test]
    fn publish_without_facts_resolves_absent(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z0-9-]{1,20}",
        issued_at in 1_000_000u64..=4_000_000_000u64,
        delta in 0u64..DEFAULT_LIFETIME_SECONDS,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);
        let ann = make_announcement(&world_key, &node_key, &world_name);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher.publish(&ann, issued_at * 1_000_000).unwrap();
        let payload = item.to_relay_payload();
        let now = issued_at + delta;

        let (signed, facts) = resolve_with_facts(&world_id, &payload, now).unwrap();
        prop_assert_eq!(facts, None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));
        prop_assert_eq!(resolve_facts(&world_id, &payload).unwrap(), None);
    }

    #[test]
    fn wrong_world_key_and_bit_flips_are_rejected(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        issued_at in 1_000_000u64..=4_000_000_000u64,
        flip_idx in any::<prop::sample::Index>(),
        flip_bit in 0u8..8u8,
    ) {
        prop_assume!(world_seed != other_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let other_id = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);
        let operator = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(&world_key, &node_key, "harbor");
        let record = make_facts(&operator, "harbor", "rules", 1, vec!["chat.say".to_owned()], issued_at);
        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let payload = publisher
            .publish_with_facts(&ann, &record, issued_at * 1_000_000)
            .unwrap()
            .to_relay_payload();

        // Wrong world key is rejected by both resolvers.
        prop_assert!(resolve_facts(&other_id, &payload).is_err());
        prop_assert!(resolve_with_facts(&other_id, &payload, issued_at + 1).is_err());

        // Flipping any bit in the relay payload breaks signature verification.
        let mut corrupted = payload.clone();
        let idx = flip_idx.index(corrupted.len());
        corrupted[idx] ^= 1u8 << flip_bit;
        prop_assert!(resolve_facts(&world_id, &corrupted).is_err());
        prop_assert!(resolve_with_facts(&world_id, &corrupted, issued_at + 1).is_err());
    }

    #[test]
    fn mismatched_binding_and_forged_operator_signature_are_rejected(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        wrong_hash in any::<[u8; 32]>(),
        sig_byte_idx in 0usize..64usize,
        sig_bit in 0u8..8u8,
        issued_at in 1_000_000u64..=4_000_000_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);
        let operator = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(&world_key, &node_key, "harbor");
        let record = make_facts(&operator, "harbor", "rules", 1, vec!["chat.say".to_owned()], issued_at);
        prop_assume!(wrong_hash != record.facts.digest_bytes());

        let mut publisher = Publisher::new(world_key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        let mut wrong_bound = ann.clone();
        wrong_bound.facts_hash = Some(wrong_hash);
        prop_assert!(
            publisher
                .publish_with_facts(&wrong_bound, &record, issued_at * 1_000_000)
                .is_err()
        );

        // Failed publish did not consume the timestamp sequence.
        let item = publisher
            .publish_with_facts(&ann, &record, issued_at * 1_000_000)
            .unwrap();
        let announcement_bytes =
            announcement_pkarr::resolve(&world_id, &item.to_relay_payload(), issued_at + 1)
                .unwrap()
                .to_bytes()
                .unwrap();

        // Corrupt the operator signature inside the facts record and re-sign the pkarr packet.
        let mut forged = record;
        forged.signature[sig_byte_idx] ^= 1u8 << sig_bit;
        let packet = announcement_pkarr::txt_packet_multi(
            &world_id,
            &[
                (RECORD_LABEL, announcement_bytes.as_slice()),
                (FACTS_RECORD_LABEL, forged.to_bytes().as_slice()),
            ],
        )
        .unwrap();
        let tampered = PkarrItem::sign_packet(&world_key, item.timestamp_us, packet).unwrap();
        let tampered_payload = tampered.to_relay_payload();

        prop_assert!(resolve_facts(&world_id, &tampered_payload).is_err());
        prop_assert!(resolve_with_facts(&world_id, &tampered_payload, issued_at + 1).is_err());
    }

    #[test]
    fn expired_announcement_is_rejected_by_resolve_with_facts(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        issued_at in 1_000_000u64..=4_000_000_000u64,
        past_expiry in 1u64..=10_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);
        let operator = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(&world_key, &node_key, "harbor");
        let record = make_facts(&operator, "harbor", "rules", 1, Vec::new(), issued_at);
        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let payload = publisher
            .publish_with_facts(&ann, &record, issued_at * 1_000_000)
            .unwrap()
            .to_relay_payload();

        let expired_now = issued_at + DEFAULT_LIFETIME_SECONDS + past_expiry;
        prop_assert!(resolve_with_facts(&world_id, &payload, expired_now).is_err());
        // Packet-level facts resolution does not enforce announcement TTL.
        prop_assert_eq!(resolve_facts(&world_id, &payload).unwrap(), Some(record));
    }

    #[test]
    fn arbitrary_garbage_payloads_never_panic(
        world_seed in any::<[u8; 32]>(),
        garbage in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let world_id = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        prop_assert!(resolve_facts(&world_id, &garbage).is_err());
        prop_assert!(resolve_with_facts(&world_id, &garbage, 1_763_500_000).is_err());
    }
}
