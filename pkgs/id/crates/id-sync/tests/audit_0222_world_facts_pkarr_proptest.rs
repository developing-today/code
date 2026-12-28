//! Property-based tests for `id_sync::world_facts_pkarr` (Crate Audit 1A, Run 0222).
//!
//! Covers `resolve_with_facts` and `resolve_facts` round-trips for announcements
//! with and without bound `SignedWorldFacts`, wrong-key and tampered-payload
//! rejection, and fail-closed parsing on arbitrary malformed relay bytes.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

const BASE_ISSUED: u64 = 1_763_500_000;

fn sample_announcement(world_key: &SigningKey, node_seed: [u8; 32], name: String) -> Announcement {
    let node = SigningKey::from_bytes(&node_seed);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name,
        description: "audit proptest world".to_owned(),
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

fn sample_facts(operator: &SigningKey, world_name: String, epoch: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name,
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "audit-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: BASE_ISSUED,
            expires_at: None,
        },
        operator,
    )
}

proptest! {
    #[test]
    fn published_packet_with_facts_round_trips_and_rejects_wrong_world_key(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{1,16}",
        epoch in 1_u64..10_000_u64,
        offset_secs in 0_u64..300_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let operator = SigningKey::from_bytes(&operator_seed);
        let ann = sample_announcement(&world_key, node_seed, world_name.clone());
        let facts = sample_facts(&operator, world_name, epoch);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let item = publisher
            .publish_with_facts(&ann, &facts, BASE_ISSUED * 1_000_000)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let payload = item.to_relay_payload();

        let (resolved_ann, resolved_facts) =
            resolve_with_facts(&world_pub, &payload, BASE_ISSUED + offset_secs)
                .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(resolved_facts, Some(facts.clone()));
        prop_assert_eq!(
            resolved_ann.announcement.facts_hash,
            Some(facts.facts.digest_bytes())
        );

        // Wrong world public key must fail closed.
        let mut wrong_pub = world_pub;
        wrong_pub[0] ^= 0xff;
        prop_assert!(resolve_facts(&wrong_pub, &payload).is_err());
        prop_assert!(resolve_with_facts(&wrong_pub, &payload, BASE_ISSUED + offset_secs).is_err());

        // Single bit flip in payload must fail signature verification.
        if let Some(last) = payload.last().copied() {
            let mut tampered = payload.clone();
            if let Some(slot) = tampered.last_mut() {
                *slot = last ^ 0x01;
            }
            prop_assert!(resolve_facts(&world_pub, &tampered).is_err());
        }
    }

    #[test]
    fn published_packet_without_facts_resolves_absent(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{1,16}",
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let ann = sample_announcement(&world_key, node_seed, world_name);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let item = publisher
            .publish(&ann, BASE_ISSUED * 1_000_000)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let payload = item.to_relay_payload();

        let (_, resolved_facts) = resolve_with_facts(&world_pub, &payload, BASE_ISSUED + 10)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(resolved_facts, None);
    }

    #[test]
    fn arbitrary_relay_payloads_fail_closed_without_panicking(
        world_pub in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 0..160),
        now in any::<u64>(),
    ) {
        prop_assert!(resolve_facts(&world_pub, &payload).is_err());
        prop_assert!(resolve_with_facts(&world_pub, &payload, now).is_err());
        let _ = facts_records(&payload, &world_pub);
    }
}

#[test]
fn facts_record_label_matches_spec() {
    assert_eq!(FACTS_RECORD_LABEL, "_idf");
}
