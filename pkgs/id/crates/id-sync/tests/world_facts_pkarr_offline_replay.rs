//! Defensive offline-replay verification suite for `id_sync::world_facts_pkarr` (Refs #18843).
//!
//! Validates pre-join `SignedWorldFacts` transport inside pkarr announcement
//! packets: verified co-transport (`_idf` beside `_ida`), absent-facts
//! round-tripping, refusal of unbound `facts_hash`, fail-closed rejection of
//! wrong world keys, tampered relay payloads, and malformed/forged facts bytes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};

const ISSUED: u64 = 1_763_500_000;

fn world_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_announcement(key: &SigningKey) -> Announcement {
    let node = SigningKey::from_bytes(&[8; 32]);
    Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: "offline replay test world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node.verifying_key().to_bytes(),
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

fn make_facts(op_seed: u8) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&[op_seed; 32]);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch: 1,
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

#[test]
fn facts_label_constant_and_verified_roundtrip_with_facts_state() {
    assert_eq!(FACTS_RECORD_LABEL, "_idf");

    let key = world_key(7);
    let world = key.verifying_key().to_bytes();
    let record = make_facts(11);
    let mut publisher = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
    let item = publisher
        .publish_with_facts(&make_announcement(&key), &record, ISSUED * 1_000_000)
        .unwrap();

    let raw_records = facts_records(&item.dns_packet, &world).unwrap();
    assert_eq!(raw_records.len(), 1);

    let (signed, facts) =
        resolve_with_facts(&world, &item.to_relay_payload(), ISSUED + 60).unwrap();
    let resolved = facts.expect("facts record must be present");
    assert_eq!(resolved, record);
    assert_eq!(
        signed.announcement.facts_hash,
        Some(record.facts.digest_bytes())
    );
    assert!(matches!(
        facts_state(&signed.announcement, Some(&resolved)),
        FactsState::Verified(_)
    ));
}

#[test]
fn packet_without_facts_resolves_to_none_and_absent_state() {
    let key = world_key(17);
    let world = key.verifying_key().to_bytes();
    let mut publisher = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
    let item = publisher
        .publish(&make_announcement(&key), ISSUED * 1_000_000)
        .unwrap();

    let payload = item.to_relay_payload();
    assert_eq!(resolve_facts(&world, &payload).unwrap(), None);

    let (signed, facts) = resolve_with_facts(&world, &payload, ISSUED + 60).unwrap();
    assert_eq!(facts, None);
    assert!(matches!(
        facts_state(&signed.announcement, facts.as_ref()),
        FactsState::Absent
    ));
}

#[test]
fn resolve_facts_and_resolve_with_facts_reject_wrong_world_key() {
    let key = world_key(27);
    let wrong_world = world_key(28).verifying_key().to_bytes();
    let record = make_facts(12);
    let mut publisher = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
    let item = publisher
        .publish_with_facts(&make_announcement(&key), &record, ISSUED * 1_000_000)
        .unwrap();
    let payload = item.to_relay_payload();

    assert!(resolve_facts(&wrong_world, &payload).is_err());
    assert!(resolve_with_facts(&wrong_world, &payload, ISSUED + 60).is_err());
}

#[test]
fn tampered_relay_payload_and_truncated_bytes_fail_closed() {
    let key = world_key(37);
    let world = key.verifying_key().to_bytes();
    let record = make_facts(13);
    let mut publisher = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
    let item = publisher
        .publish_with_facts(&make_announcement(&key), &record, ISSUED * 1_000_000)
        .unwrap();
    let mut tampered = item.to_relay_payload();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xFF;

    assert!(resolve_facts(&world, &tampered).is_err());
    assert!(resolve_with_facts(&world, &tampered, ISSUED + 60).is_err());
    assert!(resolve_facts(&world, &[]).is_err());
    assert!(resolve_facts(&world, &[0x00; 16]).is_err());
}

#[test]
fn publication_refuses_mismatched_facts_hash_without_burning_sequence() {
    let key = world_key(47);
    let world = key.verifying_key().to_bytes();
    let record = make_facts(14);
    let mut publisher = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();

    let mut mismatched = make_announcement(&key);
    mismatched.facts_hash = Some([0xAB; 32]);
    assert!(
        publisher
            .publish_with_facts(&mismatched, &record, ISSUED * 1_000_000)
            .is_err()
    );

    // Retrying at the exact same timestamp with an unbound/matching announcement succeeds.
    let item = publisher
        .publish_with_facts(&make_announcement(&key), &record, ISSUED * 1_000_000)
        .unwrap();
    let (_, facts) = resolve_with_facts(&world, &item.to_relay_payload(), ISSUED + 60).unwrap();
    assert_eq!(facts, Some(record));
}

#[test]
fn resolve_with_facts_rejects_expired_announcement_timestamp() {
    let key = world_key(57);
    let world = key.verifying_key().to_bytes();
    let record = make_facts(15);
    let mut publisher = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
    let item = publisher
        .publish_with_facts(&make_announcement(&key), &record, ISSUED * 1_000_000)
        .unwrap();
    let payload = item.to_relay_payload();

    // Far past announcement expiry must be rejected by resolve_with_facts.
    assert!(
        resolve_with_facts(
            &world,
            &payload,
            ISSUED + DEFAULT_LIFETIME_SECONDS + 3_600
        )
        .is_err()
    );
}
