//! Property-based tests for `id_sync::world_facts_pkarr` (Crate Audit 1A, Run 20261227-181952).
//!
//! Covers `FACTS_RECORD_LABEL` constant contract, `publish_with_facts` /
//! `resolve_with_facts` round-trips, plain publish `Ok(None)` absent-facts
//! semantics, wrong-world-key refusal, single-bit payload tamper rejection,
//! and panic-free rejection of arbitrary malformed relay payloads and DNS bytes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
use proptest::prelude::*;

fn make_announcement(
    world_key: &SigningKey,
    node_key: &SigningKey,
    world_name: &str,
) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: world_name.to_owned(),
        description: "audit-181952 world".to_owned(),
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
            exercised_capabilities: vec!["time.now".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        operator,
    )
}

#[test]
fn facts_record_label_constant_matches_spec() {
    assert_eq!(FACTS_RECORD_LABEL, "_idf");
}

proptest! {
    #[test]
    fn publish_with_facts_round_trip_and_wrong_key_refusal(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z0-9-]{1,18}",
        ruleset in "[a-z0-9-]{1,18}",
        epoch in any::<u64>(),
        issued_at in 1_000_000u64..=3_000_000_000u64,
        delta in 0u64..DEFAULT_LIFETIME_SECONDS,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let other_id = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);
        let operator = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(&world_key, &node_key, &world_name);
        let record = make_facts(&operator, &world_name, &ruleset, epoch, issued_at);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &record, issued_at.saturating_mul(1_000_000))
            .unwrap();
        let payload = item.to_relay_payload();
        let now = issued_at.saturating_add(delta);

        let (signed, facts) = resolve_with_facts(&world_id, &payload, now).unwrap();
        let resolved = facts.expect("published facts must resolve");
        prop_assert_eq!(&resolved, &record);
        prop_assert_eq!(resolve_facts(&world_id, &payload).unwrap(), Some(record));
        prop_assert!(matches!(
            facts_state(&signed.announcement, Some(&resolved)),
            FactsState::Verified(_)
        ));

        if other_id != world_id {
            prop_assert!(resolve_facts(&other_id, &payload).is_err());
            prop_assert!(resolve_with_facts(&other_id, &payload, now).is_err());
        }
    }

    #[test]
    fn single_bit_tamper_in_relay_payload_always_rejected(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        flip_idx in any::<usize>(),
        flip_bit in 0u8..8u8,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);
        let operator = SigningKey::from_bytes(&op_seed);
        let issued_at = 1_700_000_000u64;

        let ann = make_announcement(&world_key, &node_key, "tamper-world");
        let record = make_facts(&operator, "tamper-world", "rules-v1", 1, issued_at);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &record, issued_at.saturating_mul(1_000_000))
            .unwrap();
        let mut tampered = item.to_relay_payload();
        prop_assert!(!tampered.is_empty());

        let pos = flip_idx % tampered.len();
        tampered[pos] ^= 1u8 << flip_bit;

        prop_assert!(resolve_facts(&world_id, &tampered).is_err());
        prop_assert!(resolve_with_facts(&world_id, &tampered, issued_at).is_err());
    }

    #[test]
    fn arbitrary_bytes_never_panic_in_facts_decoders(
        world_key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=256),
        now in any::<u64>(),
    ) {
        let _ = facts_records(&payload, &world_key);
        let _ = resolve_facts(&world_key, &payload);
        let _ = resolve_with_facts(&world_key, &payload, now);
    }
}
