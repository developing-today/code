//! Property-based audit suite for `id_sync::world_facts_pkarr` (#4406, #25105).
//!
//! Covers:
//! - `Publisher::publish_with_facts` / `resolve_with_facts` round-trip, `FactsState::Verified`, and plain-resolver compatibility
//! - Absent-facts packets resolving to `Ok(None)` and `FactsState::Absent`
//! - Wrong world key and corrupted pkarr signature rejection
//! - Forged operator signature inside an otherwise valid pkarr packet
//! - Duplicate `_idf` facts records and malformed record body rejection
//! - Mismatched `facts_hash` refusal without consuming publisher sequence

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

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

fn make_announcement(world_key: &SigningKey, node_seed: &[u8; 32], name: &str) -> Announcement {
    let node = SigningKey::from_bytes(node_seed);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "property-test world".to_owned(),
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
    op_seed: &[u8; 32],
    world_name: &str,
    epoch: u64,
    issued_at: u64,
) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(op_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "audit-rules".to_owned(),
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
    #[test]
    fn publish_with_facts_roundtrips_verified_and_remains_plain_compatible(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z]{3,12}",
        epoch in 1u64..10_000,
        issued_at in 1_700_000_000u64..1_800_000_000,
        offset in 0u64..600,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_pk = key.verifying_key().to_bytes();
        let fields = make_announcement(&key, &node_seed, &world_name);
        let record = make_facts(&op_seed, &world_name, epoch, issued_at);

        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS)
            .map_err(|e| TestCaseError::fail(format!("Publisher::new failed: {e}")))?;
        let item = publisher
            .publish_with_facts(&fields, &record, issued_at.saturating_mul(1_000_000))
            .map_err(|e| TestCaseError::fail(format!("publish_with_facts failed: {e}")))?;
        let payload = item.to_relay_payload();

        let raw_records = facts_records(&item.dns_packet, &world_pk)
            .map_err(|e| TestCaseError::fail(format!("facts_records failed: {e}")))?;
        prop_assert_eq!(raw_records.len(), 1);

        let now = issued_at.saturating_add(offset);
        let (signed, facts) = resolve_with_facts(&world_pk, &payload, now)
            .map_err(|e| TestCaseError::fail(format!("resolve_with_facts failed: {e}")))?;
        prop_assert_eq!(signed.announcement.facts_hash, Some(record.facts.digest_bytes()));
        prop_assert_eq!(facts.as_ref(), Some(&record));
        prop_assert!(matches!(
            facts_state(&signed.announcement, facts.as_ref()),
            FactsState::Verified(_)
        ));

        let plain = announcement_pkarr::resolve(&world_pk, &payload, now)
            .map_err(|e| TestCaseError::fail(format!("plain resolve failed: {e}")))?;
        prop_assert_eq!(plain, signed);
    }

    #[test]
    fn publish_without_facts_resolves_absent(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z]{3,12}",
        issued_at in 1_700_000_000u64..1_800_000_000,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_pk = key.verifying_key().to_bytes();
        let fields = make_announcement(&key, &node_seed, &world_name);

        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS)
            .map_err(|e| TestCaseError::fail(format!("Publisher::new failed: {e}")))?;
        let item = publisher
            .publish(&fields, issued_at.saturating_mul(1_000_000))
            .map_err(|e| TestCaseError::fail(format!("publish failed: {e}")))?;
        let payload = item.to_relay_payload();

        let raw_records = facts_records(&item.dns_packet, &world_pk)
            .map_err(|e| TestCaseError::fail(format!("facts_records failed: {e}")))?;
        prop_assert!(raw_records.is_empty());

        let (signed, facts) = resolve_with_facts(&world_pk, &payload, issued_at.saturating_add(10))
            .map_err(|e| TestCaseError::fail(format!("resolve_with_facts failed: {e}")))?;
        prop_assert_eq!(facts, None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));
    }

    #[test]
    fn resolve_facts_refuses_wrong_world_key_and_corrupted_pkarr_sig(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        sig_idx in 0usize..64,
    ) {
        prop_assume!(world_seed != other_seed);
        let key = SigningKey::from_bytes(&world_seed);
        let world_pk = key.verifying_key().to_bytes();
        let other_pk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        let issued_at = 1_763_500_000u64;
        let fields = make_announcement(&key, &node_seed, "harbor");
        let record = make_facts(&op_seed, "harbor", 1, issued_at);

        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS)
            .map_err(|e| TestCaseError::fail(format!("Publisher::new failed: {e}")))?;
        let item = publisher
            .publish_with_facts(&fields, &record, issued_at.saturating_mul(1_000_000))
            .map_err(|e| TestCaseError::fail(format!("publish_with_facts failed: {e}")))?;
        let payload = item.to_relay_payload();

        prop_assert!(resolve_facts(&other_pk, &payload).is_err());

        let mut tampered = payload;
        tampered[sig_idx] ^= 0x01;
        prop_assert!(resolve_facts(&world_pk, &tampered).is_err());
    }

    #[test]
    fn resolve_facts_refuses_forged_operator_signature_even_when_pkarr_valid(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        flip_idx in 0usize..64,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_pk = key.verifying_key().to_bytes();
        let issued_at = 1_763_500_000u64;
        let fields = make_announcement(&key, &node_seed, "harbor");
        let record = make_facts(&op_seed, "harbor", 1, issued_at);

        let mut publisher = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS)
            .map_err(|e| TestCaseError::fail(format!("Publisher::new failed: {e}")))?;
        let item = publisher
            .publish_with_facts(&fields, &record, issued_at.saturating_mul(1_000_000))
            .map_err(|e| TestCaseError::fail(format!("publish_with_facts failed: {e}")))?;

        let ann_bytes = announcement_pkarr::resolve(&world_pk, &item.to_relay_payload(), issued_at + 10)
            .and_then(|s| s.to_bytes())
            .map_err(|e| TestCaseError::fail(format!("announcement bytes failed: {e}")))?;

        let mut forged = record;
        forged.signature[flip_idx] ^= 0x01;
        let forged_bytes = forged.to_bytes();

        let packet = announcement_pkarr::txt_packet_multi(
            &world_pk,
            &[
                (announcement_pkarr::RECORD_LABEL, ann_bytes.as_slice()),
                (FACTS_RECORD_LABEL, forged_bytes.as_slice()),
            ],
        )
        .map_err(|e| TestCaseError::fail(format!("txt_packet_multi failed: {e}")))?;
        let signed_item = PkarrItem::sign_packet(&key, item.timestamp_us, packet)
            .map_err(|e| TestCaseError::fail(format!("sign_packet failed: {e}")))?;
        let payload = signed_item.to_relay_payload();

        prop_assert!(resolve_facts(&world_pk, &payload).is_err());
        prop_assert!(resolve_with_facts(&world_pk, &payload, issued_at + 10).is_err());
    }

    #[test]
    fn resolve_facts_refuses_duplicate_records_and_malformed_body(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        malformed_body in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_pk = key.verifying_key().to_bytes();
        let issued_at = 1_763_500_000u64;
        let ts_us = issued_at.saturating_mul(1_000_000);
        let record = make_facts(&op_seed, "harbor", 1, issued_at);
        let rec_bytes = record.to_bytes();

        // Two _idf records in one packet must be refused.
        let dup_packet = announcement_pkarr::txt_packet_multi(
            &world_pk,
            &[
                (FACTS_RECORD_LABEL, rec_bytes.as_slice()),
                (FACTS_RECORD_LABEL, rec_bytes.as_slice()),
            ],
        )
        .map_err(|e| TestCaseError::fail(format!("dup txt_packet_multi failed: {e}")))?;
        let dup_item = PkarrItem::sign_packet(&key, ts_us, dup_packet)
            .map_err(|e| TestCaseError::fail(format!("sign_packet dup failed: {e}")))?;
        prop_assert!(resolve_facts(&world_pk, &dup_item.to_relay_payload()).is_err());

        // An empty _idf body is refused even earlier, at packet
        // construction: a pkarr TXT record cannot be empty.
        prop_assert!(
            announcement_pkarr::txt_packet_multi(&world_pk, &[(FACTS_RECORD_LABEL, &[][..])])
                .is_err()
        );

        // Short/malformed _idf body must be refused.
        let bad_packet = announcement_pkarr::txt_packet_multi(
            &world_pk,
            &[(FACTS_RECORD_LABEL, malformed_body.as_slice())],
        )
        .map_err(|e| TestCaseError::fail(format!("bad txt_packet_multi failed: {e}")))?;
        let bad_item = PkarrItem::sign_packet(&key, ts_us, bad_packet)
            .map_err(|e| TestCaseError::fail(format!("sign_packet bad failed: {e}")))?;
        prop_assert!(resolve_facts(&world_pk, &bad_item.to_relay_payload()).is_err());
    }

    #[test]
    fn publish_with_facts_rejects_mismatched_hash_without_consuming_sequence(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        wrong_hash in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let issued_at = 1_763_500_000u64;
        let ts_us = issued_at.saturating_mul(1_000_000);
        let record = make_facts(&op_seed, "harbor", 1, issued_at);
        prop_assume!(wrong_hash != record.facts.digest_bytes());

        let mut publisher = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS)
            .map_err(|e| TestCaseError::fail(format!("Publisher::new failed: {e}")))?;
        let mut mismatched = make_announcement(&key, &node_seed, "harbor");
        mismatched.facts_hash = Some(wrong_hash);

        prop_assert!(publisher.publish_with_facts(&mismatched, &record, ts_us).is_err());

        let clean = make_announcement(&key, &node_seed, "harbor");
        let item = publisher
            .publish_with_facts(&clean, &record, ts_us)
            .map_err(|e| TestCaseError::fail(format!("follow-up publish failed: {e}")))?;
        prop_assert_eq!(item.timestamp_us, ts_us);
    }
}
