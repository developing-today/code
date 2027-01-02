//! Property-based tests for `id_sync::world_facts_pkarr`:
//! `Publisher::publish_with_facts` and `resolve_with_facts` round-trips,
//! absent-facts handling, mismatched pre-bound `facts_hash` rejection,
//! wrong-key and payload-tamper failure paths, and arbitrary-byte panic safety.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{self, DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

const BASE_ISSUED: u64 = 1_763_500_000;

fn make_announcement(world_key: &SigningKey, node_seed: u8, name: String) -> Announcement {
    let node = SigningKey::from_bytes(&[node_seed; 32]);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name,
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

fn make_facts(
    operator_seed: u8,
    world_name: String,
    ruleset: String,
    epoch: u64,
    issued_at: u64,
) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&[operator_seed; 32]);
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
    fn publish_with_facts_roundtrip_verifies_and_binds_facts_hash(
        seed_pair in (1_u8..=250_u8, 1_u8..=250_u8)
            .prop_filter("endpoint seed differs from world seed", |(world, node)| world != node),
        op_seed in 1_u8..=250_u8,
        world_name in "[a-z][a-z0-9-]{1,14}",
        ruleset in "[a-z][a-z0-9-]{1,14}",
        epoch in 1_u64..=10_000_u64,
        offset_secs in 0_u64..=50_000_u64,
    ) {
        let (world_seed, node_seed) = seed_pair;
        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");
        let issued = BASE_ISSUED.saturating_add(offset_secs);
        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_pub = key.verifying_key().to_bytes();
        let ann = make_announcement(&key, node_seed, world_name.clone());
        let record = make_facts(op_seed, world_name, ruleset, epoch, issued);

        let mut publisher = match Publisher::new(key, DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("Publisher::new failed: {err}"))),
        };
        let item = match publisher.publish_with_facts(&ann, &record, issued.saturating_mul(1_000_000))
        {
            Ok(i) => i,
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "publish_with_facts failed: {err}"
                )));
            }
        };

        let raw_records = match facts_records(&item.dns_packet, &world_pub) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("facts_records failed: {err}"))),
        };
        prop_assert_eq!(raw_records.len(), 1);

        let payload = item.to_relay_payload();
        let now = issued.saturating_add(60);
        let (signed, facts) = match resolve_with_facts(&world_pub, &payload, now) {
            Ok(pair) => pair,
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "resolve_with_facts failed: {err}"
                )));
            }
        };

        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        prop_assert_eq!(facts.as_ref(), Some(&record));
        prop_assert!(matches!(
            facts_state(&signed.announcement, facts.as_ref()),
            FactsState::Verified(_)
        ));

        let plain = match announcement_pkarr::resolve(&world_pub, &payload, now) {
            Ok(s) => s,
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "announcement_pkarr::resolve failed: {err}"
                )));
            }
        };
        prop_assert_eq!(plain, signed);
    }

    #[test]
    fn publish_without_facts_resolves_absent(
        seed_pair in (1_u8..=250_u8, 1_u8..=250_u8)
            .prop_filter("endpoint seed differs from world seed", |(world, node)| world != node),
        world_name in "[a-z][a-z0-9-]{1,14}",
        offset_secs in 0_u64..=50_000_u64,
    ) {
        let (world_seed, node_seed) = seed_pair;
        let issued = BASE_ISSUED.saturating_add(offset_secs);
        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_pub = key.verifying_key().to_bytes();
        let ann = make_announcement(&key, node_seed, world_name);

        let mut publisher = match Publisher::new(key, DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("Publisher::new failed: {err}"))),
        };
        let item = match publisher.publish(&ann, issued.saturating_mul(1_000_000)) {
            Ok(i) => i,
            Err(err) => return Err(TestCaseError::fail(format!("publish failed: {err}"))),
        };

        let raw_records = match facts_records(&item.dns_packet, &world_pub) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("facts_records failed: {err}"))),
        };
        prop_assert!(raw_records.is_empty());

        let payload = item.to_relay_payload();
        let (signed, facts) = match resolve_with_facts(&world_pub, &payload, issued.saturating_add(60))
        {
            Ok(pair) => pair,
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "resolve_with_facts failed: {err}"
                )));
            }
        };
        prop_assert_eq!(facts, None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));
    }

    #[test]
    fn wrong_world_key_or_bit_flip_fails_resolution(
        world_seed in 1_u8..=240_u8,
        other_delta in 1_u8..=10_u8,
        flip_idx in 0_usize..=512_usize,
        flip_mask in 1_u8..=255_u8,
    ) {
        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_pub = key.verifying_key().to_bytes();
        let wrong_pub = SigningKey::from_bytes(&[world_seed.wrapping_add(other_delta); 32])
            .verifying_key()
            .to_bytes();
        let ann = make_announcement(
            &key,
            world_seed.wrapping_add(other_delta),
            "harbor".to_owned(),
        );
        let record = make_facts(11, "harbor".to_owned(), "rules".to_owned(), 1, BASE_ISSUED);

        let mut publisher = match Publisher::new(key, DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("Publisher::new failed: {err}"))),
        };
        let item = match publisher.publish_with_facts(
            &ann,
            &record,
            BASE_ISSUED.saturating_mul(1_000_000),
        ) {
            Ok(i) => i,
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "publish_with_facts failed: {err}"
                )));
            }
        };
        let payload = item.to_relay_payload();

        // Resolving with a different world key must fail.
        prop_assert!(resolve_facts(&wrong_pub, &payload).is_err());
        prop_assert!(resolve_with_facts(&wrong_pub, &payload, BASE_ISSUED + 60).is_err());

        // Flipping any byte in the signed relay payload must fail verification.
        if !payload.is_empty() {
            let mut tampered = payload;
            let pos = flip_idx % tampered.len();
            if let Some(byte) = tampered.get_mut(pos) {
                *byte ^= flip_mask;
            }
            prop_assert!(resolve_facts(&world_pub, &tampered).is_err());
            prop_assert!(resolve_with_facts(&world_pub, &tampered, BASE_ISSUED + 60).is_err());
        }
    }

    #[test]
    fn mismatched_prebound_facts_hash_is_refused(
        world_seed in 1_u8..=250_u8,
        xor_byte in 1_u8..=255_u8,
    ) {
        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let record = make_facts(13, "harbor".to_owned(), "rules".to_owned(), 2, BASE_ISSUED);
        let mut wrong_hash = record.facts.digest_bytes();
        wrong_hash[0] ^= xor_byte;

        let mut ann = make_announcement(&key, 8, "harbor".to_owned());
        ann.facts_hash = Some(wrong_hash);

        let mut publisher = match Publisher::new(key, DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("Publisher::new failed: {err}"))),
        };
        prop_assert!(
            publisher
                .publish_with_facts(&ann, &record, BASE_ISSUED.saturating_mul(1_000_000))
                .is_err()
        );
    }

    #[test]
    fn arbitrary_bytes_never_panic_in_resolve_facts_or_facts_records(
        world_seed in 1_u8..=250_u8,
        raw in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let world_pub = SigningKey::from_bytes(&[world_seed; 32])
            .verifying_key()
            .to_bytes();
        // Arbitrary bytes should never panic; random payloads are not valid signed pkarr items.
        prop_assert!(resolve_facts(&world_pub, &raw).is_err());
        let _ = facts_records(&raw, &world_pub);
    }
}
