//! Cross-module property-based tests spanning `announcement`,
//! `announcement_pkarr`, `world_facts_pkarr`, `announcement_relay`, and
//! `discovery_join::facts_state`.
//!
//! Verifies end-to-end signed announcement + pre-join facts PKARR packet
//! round-trips, relay payload framing, tamper refusal, z32 encoding stability,
//! and `RelaySinks` URL validation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, PkarrItem, Publisher, resolve, z32_encode,
};
use id_sync::announcement_relay::RelaySinks;
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{resolve_facts, resolve_with_facts};
use proptest::prelude::*;

const ISSUED: u64 = 1_763_500_000;

fn build_fields(
    world_key: &SigningKey,
    node_seed: [u8; 32],
    name: String,
    desc: String,
) -> Announcement {
    let node_key = SigningKey::from_bytes(&node_seed);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name,
        description: desc,
        subject: Subject::Endpoint {
            node_id: node_key.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["pkarr".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

fn build_facts(op_seed: [u8; 32], world: &str, epoch: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&op_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "rules-v1".to_owned(),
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
    #[test]
    fn pkarr_publish_with_facts_roundtrips_and_verifies_join_facts_state(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{0,16}",
        desc in "[a-z ]{1,32}",
        epoch in 1u64..10_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let fields = build_fields(&world_key, node_seed, name.clone(), desc.clone());
        let facts = build_facts(op_seed, &name, epoch);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&fields, &facts, ISSUED * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();

        // Relay payload round-trip + signature verification.
        let decoded_item = PkarrItem::from_relay_payload(&payload).unwrap();
        prop_assert_eq!(decoded_item.clone(), item);
        decoded_item.verify(&world_id).unwrap();

        // Full announcement + facts resolution.
        let (signed_ann, resolved_facts) =
            resolve_with_facts(&world_id, &payload, ISSUED + 60).unwrap();
        prop_assert_eq!(signed_ann.announcement.name.as_str(), name.as_str());
        prop_assert_eq!(signed_ann.announcement.description.as_str(), desc.as_str());
        prop_assert_eq!(
            signed_ann.announcement.facts_hash,
            Some(facts.facts.digest_bytes())
        );
        let resolved_facts = resolved_facts.expect("facts record must be present");
        prop_assert_eq!(resolved_facts.clone(), facts);

        // Plain announcement resolver & standalone facts resolver both agree.
        let plain_ann = resolve(&world_id, &payload, ISSUED + 60).unwrap();
        prop_assert_eq!(plain_ann, signed_ann.clone());
        let standalone_facts = resolve_facts(&world_id, &payload).unwrap();
        prop_assert_eq!(standalone_facts, Some(resolved_facts.clone()));

        // Discovery join facts_state must verify cleanly.
        let state = facts_state(&signed_ann.announcement, Some(&resolved_facts));
        prop_assert!(matches!(state, FactsState::Verified(_)), "expected FactsState::Verified");
    }

    #[test]
    fn tampering_any_relay_payload_byte_fails_closed(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        flip_idx in 0usize..512usize,
        flip_mask in 1u8..=255u8,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let fields = build_fields(&world_key, node_seed, "harbor".to_owned(), "desc".to_owned());
        let facts = build_facts(op_seed, "harbor", 1);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&fields, &facts, ISSUED * 1_000_000)
            .unwrap();
        let mut payload = item.to_relay_payload();
        let idx = flip_idx % payload.len();
        payload[idx] ^= flip_mask;

        prop_assert!(resolve_with_facts(&world_id, &payload, ISSUED + 60).is_err());
        prop_assert!(resolve(&world_id, &payload, ISSUED + 60).is_err());
    }

    #[test]
    fn z32_encode_is_deterministic_and_relay_sinks_follow_url_contract(
        key_bytes in any::<[u8; 32]>(),
        host in "[a-z0-9]{1,12}",
    ) {
        let enc1 = z32_encode(&key_bytes);
        let enc2 = z32_encode(&key_bytes);
        prop_assert_eq!(enc1.as_str(), enc2.as_str());
        prop_assert_eq!(enc1.len(), 52);

        let https_url = format!("https://{host}.example.com/pkarr");
        let sinks = RelaySinks::new([https_url.as_str()]).unwrap();
        prop_assert_eq!(sinks.bases().len(), 1);
        // A base listed twice is refused, not deduplicated.
        prop_assert!(RelaySinks::new([https_url.as_str(), https_url.as_str()]).is_err());

        // Current production contract (announcement_relay.rs
        // `RelaySinks::new`): each base must be an `http` OR `https`
        // URL — plain http is accepted by design (the production unit
        // test accepts `http://127.0.0.1:8080`), and no separate
        // https-only validation entry point exists. An empty list is
        // likewise valid and publishes nowhere.
        let http_url = format!("http://{host}.example.com/pkarr");
        let http_sinks = RelaySinks::new([http_url.as_str()]).unwrap();
        prop_assert_eq!(http_sinks.bases().len(), 1);
        prop_assert_eq!(http_sinks.bases()[0].as_str(), http_url.as_str());
        let empty_sinks = RelaySinks::new(std::iter::empty::<&str>()).unwrap();
        prop_assert!(empty_sinks.bases().is_empty());

        // What is still refused: a base with no http/https scheme, and
        // a base carrying a query string.
        prop_assert!(RelaySinks::new([host.as_str()]).is_err());
        let query_url = format!("https://{host}.example.com/pkarr?k=1");
        prop_assert!(RelaySinks::new([query_url.as_str()]).is_err());
    }
}
