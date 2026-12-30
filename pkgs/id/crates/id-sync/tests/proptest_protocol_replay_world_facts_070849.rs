#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `protocol`, `replay`, and `world_facts_pkarr`.
//! Refs #4406, #20785.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::protocol::META_PROTOCOL_DOMAIN;
use id_sync::replay::{ALPN as REPLAY_ALPN, Replica as ReplayReplica};
use id_sync::world_facts_pkarr::{FACTS_RECORD_LABEL, resolve_facts, resolve_with_facts};
use proptest::prelude::*;

const ISSUED: u64 = 1_763_500_000;

proptest! {
    #[test]
    fn world_facts_pkarr_publish_and_resolve_roundtrip_and_tamper_rejection(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        epoch in 1u64..1_000,
        offset_secs in 1u64..600,
        flip_pos in 0usize..64,
    ) {
        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");
        prop_assert_eq!(META_PROTOCOL_DOMAIN, "id/sync/meta");
        prop_assert_eq!(REPLAY_ALPN, b"/id/replay/1");

        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let op_key = SigningKey::from_bytes(&op_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();

        let ann = Announcement {
            world_id,
            name: "harbor".to_owned(),
            description: "test world".to_owned(),
            subject: Subject::Endpoint { node_id, relay: None },
            occupancy: Occupancy::HasRoom,
            tags: vec!["calm".to_owned()],
            visibility: Visibility::Listed,
            issued_at: 0,
            expires_at: 1,
            seq: 0,
            facts_hash: None,
        };
        let facts = SignedWorldFacts::sign(
            WorldFacts {
                format_version: WORLD_FACTS_FORMAT_VERSION,
                hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
                world: "harbor".to_owned(),
                operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
                epoch,
                ruleset: "rules".to_owned(),
                exercised_capabilities: vec!["chat.say".to_owned()],
                persistence_policy: PersistencePolicy::LocalDurable,
                platform_digest: "00".repeat(32),
                issued_at: ISSUED,
                expires_at: None,
            },
            &op_key,
        );

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &facts, ISSUED * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();

        let (resolved_ann, resolved_facts) =
            resolve_with_facts(&world_id, &payload, ISSUED + offset_secs).unwrap();
        prop_assert_eq!(
            resolved_ann.announcement.facts_hash,
            Some(facts.facts.digest_bytes())
        );
        prop_assert_eq!(resolved_facts, Some(facts));

        // Flipping a byte in the signed pkarr payload breaks signature verification.
        let mut tampered = payload;
        let idx = flip_pos % tampered.len();
        tampered[idx] ^= 0xff;
        prop_assert!(resolve_facts(&world_id, &tampered).is_err());
    }

    #[test]
    fn replay_replica_opens_cleanly_for_arbitrary_pin_and_writer_sets(
        pin_count in 0usize..5,
        writer_seeds in proptest::collection::vec(any::<[u8; 32]>(), 0..4),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let pins: Vec<String> = (0..pin_count)
            .map(|i| {
                let pin_key = SigningKey::from_bytes(&[i as u8 + 1; 32]);
                pin_key
                    .verifying_key()
                    .to_bytes()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            })
            .collect();
        let writers: Vec<iroh::EndpointId> = writer_seeds
            .iter()
            .map(|s| iroh::SecretKey::from_bytes(s).public())
            .collect();
        let replica = ReplayReplica::open(dir.path(), &pins, &writers);
        prop_assert!(replica.is_ok());
    }
}
