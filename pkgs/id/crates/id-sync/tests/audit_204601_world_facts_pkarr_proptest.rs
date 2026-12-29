//! Property-based tests for `id_sync::world_facts_pkarr` (Run 160 audit).
//!
//! Covers `Publisher::publish_with_facts` / `resolve_with_facts` round-trips,
//! `facts_records` extraction, `FactsState::Verified` and `FactsState::Absent`
//! integration, forged operator-signature and wrong-world-key rejection, and
//! mismatched `facts_hash` refusal without consuming sequence/timestamp state.
//! Refs #18843.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

const ISSUED: u64 = 1_763_500_000;

fn make_announcement(world_seed: u8, name: &str) -> Announcement {
    let world_key = SigningKey::from_bytes(&[world_seed; 32]);
    let node_key = SigningKey::from_bytes(&[world_seed.wrapping_add(1); 32]);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: format!("{name} world"),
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

fn make_facts(operator_seed: u8, world_name: &str, epoch: u64, ruleset: &str) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&[operator_seed; 32]);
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
    #[test]
    fn publish_with_facts_roundtrips_and_verifies(
        world_seed in 1u8..=80,
        operator_seed in 81u8..=160,
        epoch in 1u64..=10_000,
        name in "[a-z]{3,10}",
        ruleset in "[a-z]{3,10}",
        offset in 0u64..(DEFAULT_LIFETIME_SECONDS - 1),
    ) {
        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_pk = key.verifying_key().to_bytes();
        let record = make_facts(operator_seed, &name, epoch, &ruleset);
        let ann = make_announcement(world_seed, &name);

        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &record, ISSUED * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();

        let raw_records = facts_records(&item.dns_packet, &world_pk).unwrap();
        prop_assert_eq!(raw_records.len(), 1);

        let (signed, resolved_facts) =
            resolve_with_facts(&world_pk, &payload, ISSUED + offset).unwrap();
        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        let got_facts = resolved_facts.unwrap();
        prop_assert_eq!(&got_facts, &record);
        prop_assert!(matches!(
            facts_state(&signed.announcement, Some(&got_facts)),
            FactsState::Verified(_)
        ));
    }

    #[test]
    fn publish_without_facts_resolves_absent(
        world_seed in 1u8..=80,
        name in "[a-z]{3,10}",
    ) {
        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_pk = key.verifying_key().to_bytes();
        let ann = make_announcement(world_seed, &name);

        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher.publish(&ann, ISSUED * 1_000_000).unwrap();
        let (signed, facts) =
            resolve_with_facts(&world_pk, &item.to_relay_payload(), ISSUED + 30).unwrap();
        prop_assert_eq!(facts, None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));
    }

    #[test]
    fn forged_facts_signature_and_wrong_world_key_are_rejected(
        world_seed in 1u8..=80,
        other_world_seed in 81u8..=160,
        operator_seed in 161u8..=240,
        flip_idx in 0usize..64,
    ) {
        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_pk = key.verifying_key().to_bytes();
        let other_pk = SigningKey::from_bytes(&[other_world_seed; 32])
            .verifying_key()
            .to_bytes();
        let record = make_facts(operator_seed, "harbor", 1, "rules");
        let ann = make_announcement(world_seed, "harbor");

        let mut publisher = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &record, ISSUED * 1_000_000)
            .unwrap();
        let valid_payload = item.to_relay_payload();

        // Resolving under a different world key must fail.
        prop_assert!(resolve_facts(&other_pk, &valid_payload).is_err());

        // Corrupting the operator signature inside a validly signed pkarr packet must fail.
        let mut forged = record;
        forged.signature[flip_idx] ^= 0x01;
        let ann_bytes = announcement_pkarr::resolve(&world_pk, &valid_payload, ISSUED + 30)
            .unwrap()
            .to_bytes()
            .unwrap();
        let packet = announcement_pkarr::txt_packet_multi(
            &world_pk,
            &[
                (announcement_pkarr::RECORD_LABEL, ann_bytes.as_slice()),
                (FACTS_RECORD_LABEL, forged.to_bytes().as_slice()),
            ],
        )
        .unwrap();
        let tampered = PkarrItem::sign_packet(&key, item.timestamp_us, packet).unwrap();
        prop_assert!(resolve_facts(&world_pk, &tampered.to_relay_payload()).is_err());
        prop_assert!(resolve_with_facts(&world_pk, &tampered.to_relay_payload(), ISSUED + 30).is_err());
    }

    #[test]
    fn mismatched_facts_hash_refused_without_consuming_timestamp(
        world_seed in 1u8..=80,
        operator_seed in 81u8..=160,
        wrong_hash in any::<[u8; 32]>(),
    ) {
        let record = make_facts(operator_seed, "harbor", 1, "rules");
        prop_assume!(wrong_hash != record.facts.digest_bytes());

        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let mut bad_ann = make_announcement(world_seed, "harbor");
        bad_ann.facts_hash = Some(wrong_hash);

        prop_assert!(
            publisher
                .publish_with_facts(&bad_ann, &record, ISSUED * 1_000_000)
                .is_err()
        );

        let good_ann = make_announcement(world_seed, "harbor");
        let ok = publisher
            .publish_with_facts(&good_ann, &record, ISSUED * 1_000_000)
            .unwrap();
        prop_assert_eq!(ok.timestamp_us, ISSUED * 1_000_000);
    }
}
