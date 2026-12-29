//! Property-based invariant tests for `id_sync::world_facts_pkarr`.
//!
//! Refs #18843.

#![forbid(unsafe_code)]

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

const BASE_ISSUED: u64 = 1_763_500_000;

fn make_announcement(world_key: &SigningKey, node_seed: [u8; 32], name: String) -> Announcement {
    let node = SigningKey::from_bytes(&node_seed);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name,
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node.verifying_key().to_bytes(),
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

fn make_facts(
    operator_seed: [u8; 32],
    world_name: String,
    epoch: u64,
    ruleset: String,
    issued_at: u64,
) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_seed);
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
            issued_at,
            expires_at: None,
        },
        &operator,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_publish_with_facts_roundtrips_and_verifies_join_state(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{0,15}",
        ruleset in "[a-z][a-z0-9-]{0,15}",
        epoch in 1u64..=10_000u64,
        offset_secs in 0u64..=300u64,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_pub = key.verifying_key().to_bytes();
        let ann = make_announcement(&key, node_seed, world_name.clone());
        let record = make_facts(operator_seed, world_name, epoch, ruleset, BASE_ISSUED);

        let pub_res = Publisher::new(key, DEFAULT_LIFETIME_SECONDS);
        prop_assert!(pub_res.is_ok());
        if let Ok(mut publisher) = pub_res {
            let item_res = publisher.publish_with_facts(
                &ann,
                &record,
                BASE_ISSUED.saturating_mul(1_000_000),
            );
            prop_assert!(item_res.is_ok());
            if let Ok(item) = item_res {
                let payload = item.to_relay_payload();
                let now = BASE_ISSUED.saturating_add(offset_secs);

                // facts_records extracts exactly one `_idf` record matching record.to_bytes()
                let recs_res = facts_records(&item.dns_packet, &world_pub);
                prop_assert!(recs_res.is_ok());
                if let Ok(recs) = recs_res {
                    prop_assert_eq!(recs.len(), 1);
                    let record_bytes = record.to_bytes();
                    prop_assert_eq!(recs.first().map(Vec::as_slice), Some(record_bytes.as_slice()));
                }

                // resolve_with_facts returns both announcement and verified facts
                let res = resolve_with_facts(&world_pub, &payload, now);
                prop_assert!(res.is_ok());
                if let Ok((signed, maybe_facts)) = res {
                    prop_assert_eq!(
                        signed.announcement.facts_hash,
                        Some(record.facts.digest_bytes())
                    );
                    prop_assert_eq!(maybe_facts.as_ref(), Some(&record));
                    prop_assert!(matches!(
                        facts_state(&signed.announcement, maybe_facts.as_ref()),
                        FactsState::Verified(_)
                    ));
                }

                // Standalone resolve_facts matches
                let only_facts = resolve_facts(&world_pub, &payload);
                prop_assert!(only_facts.is_ok());
                if let Ok(f) = only_facts {
                    prop_assert_eq!(f, Some(record));
                }
            }
        }
    }

    #[test]
    fn prop_publish_without_facts_resolves_to_none_and_absent_state(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{0,15}",
        offset_secs in 0u64..=300u64,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_pub = key.verifying_key().to_bytes();
        let ann = make_announcement(&key, node_seed, world_name);

        let pub_res = Publisher::new(key, DEFAULT_LIFETIME_SECONDS);
        prop_assert!(pub_res.is_ok());
        if let Ok(mut publisher) = pub_res {
            let item_res = publisher.publish(&ann, BASE_ISSUED.saturating_mul(1_000_000));
            prop_assert!(item_res.is_ok());
            if let Ok(item) = item_res {
                let payload = item.to_relay_payload();
                let now = BASE_ISSUED.saturating_add(offset_secs);

                let recs_res = facts_records(&item.dns_packet, &world_pub);
                prop_assert!(recs_res.is_ok());
                if let Ok(recs) = recs_res {
                    prop_assert!(recs.is_empty());
                }

                let res = resolve_with_facts(&world_pub, &payload, now);
                prop_assert!(res.is_ok());
                if let Ok((signed, maybe_facts)) = res {
                    prop_assert_eq!(maybe_facts, None);
                    prop_assert!(matches!(
                        facts_state(&signed.announcement, None),
                        FactsState::Absent
                    ));
                }
            }
        }
    }

    #[test]
    fn prop_wrong_world_key_or_payload_bitflip_is_rejected(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        flip_idx in 0usize..256usize,
        flip_mask in 1u8..=255u8,
    ) {
        prop_assume!(world_seed != other_seed);
        let key = SigningKey::from_bytes(&world_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let world_pub = key.verifying_key().to_bytes();
        let other_pub = other_key.verifying_key().to_bytes();

        let ann = make_announcement(&key, node_seed, "harbor".to_owned());
        let record = make_facts(
            operator_seed,
            "harbor".to_owned(),
            1,
            "rules".to_owned(),
            BASE_ISSUED,
        );

        if let Ok(mut publisher) = Publisher::new(key, DEFAULT_LIFETIME_SECONDS)
            && let Ok(item) = publisher.publish_with_facts(
                &ann,
                &record,
                BASE_ISSUED.saturating_mul(1_000_000),
            )
        {
            let payload = item.to_relay_payload();
            // Wrong world key fails both resolve_facts and resolve_with_facts
            prop_assert!(resolve_facts(&other_pub, &payload).is_err());
            prop_assert!(resolve_with_facts(&other_pub, &payload, BASE_ISSUED + 10).is_err());

            // Single byte mutation anywhere in relay payload fails verification
            if !payload.is_empty() {
                let mut mutated = payload.clone();
                let idx = flip_idx % mutated.len();
                if let Some(slot) = mutated.get_mut(idx) {
                    *slot ^= flip_mask;
                }
                prop_assert!(resolve_facts(&world_pub, &mutated).is_err());
                prop_assert!(resolve_with_facts(&world_pub, &mutated, BASE_ISSUED + 10).is_err());
            }
        }
    }

    #[test]
    fn prop_forged_operator_signature_bitflip_is_rejected_even_with_valid_world_packet(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        sig_byte_idx in 0usize..64usize,
        flip_mask in 1u8..=255u8,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_pub = key.verifying_key().to_bytes();
        let ann = make_announcement(&key, node_seed, "harbor".to_owned());
        let record = make_facts(
            operator_seed,
            "harbor".to_owned(),
            1,
            "rules".to_owned(),
            BASE_ISSUED,
        );

        if let Ok(mut publisher) = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS)
            && let Ok(item) = publisher.publish_with_facts(
                &ann,
                &record,
                BASE_ISSUED.saturating_mul(1_000_000),
            )
            && let Ok(signed) =
                announcement_pkarr::resolve(&world_pub, &item.to_relay_payload(), BASE_ISSUED + 10)
            && let Ok(ann_bytes) = signed.to_bytes()
        {
            let mut forged = record;
            if let Some(slot) = forged.signature.get_mut(sig_byte_idx) {
                *slot ^= flip_mask;
            }
            if let Ok(packet) = txt_packet_multi(
                &world_pub,
                &[
                    (RECORD_LABEL, ann_bytes.as_slice()),
                    (FACTS_RECORD_LABEL, forged.to_bytes().as_slice()),
                ],
            ) && let Ok(tampered) = PkarrItem::sign_packet(&key, item.timestamp_us, packet)
            {
                let payload = tampered.to_relay_payload();
                prop_assert!(resolve_facts(&world_pub, &payload).is_err());
                prop_assert!(resolve_with_facts(&world_pub, &payload, BASE_ISSUED + 10).is_err());
            }
        }
    }

    #[test]
    fn prop_duplicate_facts_records_in_packet_are_rejected(
        world_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        epoch in 1u64..=100u64,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_pub = key.verifying_key().to_bytes();
        let rec1 = make_facts(
            operator_seed,
            "harbor".to_owned(),
            epoch,
            "rules".to_owned(),
            BASE_ISSUED,
        );
        let rec2 = make_facts(
            operator_seed,
            "harbor".to_owned(),
            epoch.saturating_add(1),
            "rules".to_owned(),
            BASE_ISSUED,
        );
        let b1 = rec1.to_bytes();
        let b2 = rec2.to_bytes();

        if let Ok(packet) = txt_packet_multi(
            &world_pub,
            &[
                (FACTS_RECORD_LABEL, b1.as_slice()),
                (FACTS_RECORD_LABEL, b2.as_slice()),
            ],
        ) && let Ok(item) =
            PkarrItem::sign_packet(&key, BASE_ISSUED.saturating_mul(1_000_000), packet)
        {
            let recs_res = facts_records(&item.dns_packet, &world_pub);
            prop_assert!(recs_res.is_ok());
            if let Ok(recs) = recs_res {
                prop_assert_eq!(recs.len(), 2);
            }
            prop_assert!(resolve_facts(&world_pub, &item.to_relay_payload()).is_err());
        }
    }

    #[test]
    fn prop_arbitrary_bytes_never_panic_on_facts_parsers(
        world_key in any::<[u8; 32]>(),
        raw in prop::collection::vec(any::<u8>(), 0..=256),
        now in any::<u64>(),
    ) {
        let _ = facts_records(&raw, &world_key);
        let _ = resolve_facts(&world_key, &raw);
        let _ = resolve_with_facts(&world_key, &raw, now);
    }
}
