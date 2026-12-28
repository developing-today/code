#![allow(clippy::unwrap_used, clippy::expect_used)]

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

fn make_announcement(world_key: &SigningKey, node_key: &SigningKey) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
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

fn make_facts(op_key: &SigningKey, epoch: u64, issued_at: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        op_key,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_publish_with_facts_round_trips_and_verifies(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        epoch in 1u64..10_000u64,
        issued_at in 1_700_000_000u64..1_800_000_000u64,
        delta in 0u64..300u64,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let node_sk = SigningKey::from_bytes(&node_seed);
        let op_sk = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(&world_sk, &node_sk);
        let facts = make_facts(&op_sk, epoch, issued_at);

        let mut publisher = Publisher::new(world_sk, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &facts, issued_at * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();
        let now = issued_at.saturating_add(delta);

        let (signed, resolved_facts) = resolve_with_facts(&world_vk, &payload, now).unwrap();
        prop_assert_eq!(signed.announcement.facts_hash, Some(facts.facts.digest_bytes()));
        let resolved_facts = resolved_facts.unwrap();
        prop_assert_eq!(&resolved_facts, &facts);
        prop_assert!(matches!(
            facts_state(&signed.announcement, Some(&resolved_facts)),
            FactsState::Verified(_)
        ));
        prop_assert_eq!(
            announcement_pkarr::resolve(&world_vk, &payload, now).unwrap(),
            signed
        );
        prop_assert_eq!(facts_records(&item.dns_packet, &world_vk).unwrap().len(), 1);
    }

    #[test]
    fn prop_publish_without_facts_resolves_absent(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..1_800_000_000u64,
        delta in 0u64..300u64,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let node_sk = SigningKey::from_bytes(&node_seed);
        let ann = make_announcement(&world_sk, &node_sk);

        let mut publisher = Publisher::new(world_sk, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher.publish(&ann, issued_at * 1_000_000).unwrap();
        let payload = item.to_relay_payload();
        let now = issued_at.saturating_add(delta);

        let (signed, resolved_facts) = resolve_with_facts(&world_vk, &payload, now).unwrap();
        prop_assert!(resolved_facts.is_none());
        prop_assert!(facts_records(&item.dns_packet, &world_vk).unwrap().is_empty());
        prop_assert!(matches!(
            facts_state(&signed.announcement, resolved_facts.as_ref()),
            FactsState::Absent
        ));
    }

    #[test]
    fn prop_forged_facts_signature_rejected_by_resolve_facts(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        flip_idx in 0usize..64usize,
    ) {
        let issued_at = 1_763_500_000u64;
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let node_sk = SigningKey::from_bytes(&node_seed);
        let op_sk = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(&world_sk, &node_sk);
        let facts = make_facts(&op_sk, 1, issued_at);
        let mut publisher = Publisher::new(world_sk.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &facts, issued_at * 1_000_000)
            .unwrap();

        let ann_bytes = announcement_pkarr::resolve(&world_vk, &item.to_relay_payload(), issued_at)
            .unwrap()
            .to_bytes()
            .unwrap();
        let mut forged = facts;
        forged.signature[flip_idx] ^= 0x01;
        let forged_bytes = forged.to_bytes();

        let dns_packet = announcement_pkarr::txt_packet_multi(
            &world_vk,
            &[
                (announcement_pkarr::RECORD_LABEL, ann_bytes.as_slice()),
                (FACTS_RECORD_LABEL, forged_bytes.as_slice()),
            ],
        )
        .unwrap();
        let tampered_item = PkarrItem::sign_packet(&world_sk, issued_at * 1_000_000, dns_packet).unwrap();
        let payload = tampered_item.to_relay_payload();

        prop_assert!(resolve_facts(&world_vk, &payload).is_err());
        prop_assert!(resolve_with_facts(&world_vk, &payload, issued_at).is_err());
    }

    #[test]
    fn prop_wrong_world_key_rejected_by_resolve_facts(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
    ) {
        prop_assume!(world_seed != other_seed);
        let issued_at = 1_763_500_000u64;
        let world_sk = SigningKey::from_bytes(&world_seed);
        let other_vk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        let node_sk = SigningKey::from_bytes(&node_seed);
        let op_sk = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(&world_sk, &node_sk);
        let facts = make_facts(&op_sk, 1, issued_at);
        let mut publisher = Publisher::new(world_sk, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &facts, issued_at * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();

        prop_assert!(resolve_facts(&other_vk, &payload).is_err());
        prop_assert!(resolve_with_facts(&other_vk, &payload, issued_at).is_err());
    }

    #[test]
    fn prop_duplicate_idf_txt_records_rejected(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
    ) {
        let issued_at = 1_763_500_000u64;
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let op_sk = SigningKey::from_bytes(&op_seed);
        let facts_bytes = make_facts(&op_sk, 1, issued_at).to_bytes();

        let dns_packet = announcement_pkarr::txt_packet_multi(
            &world_vk,
            &[
                (FACTS_RECORD_LABEL, facts_bytes.as_slice()),
                (FACTS_RECORD_LABEL, facts_bytes.as_slice()),
            ],
        )
        .unwrap();
        let item = PkarrItem::sign_packet(&world_sk, issued_at * 1_000_000, dns_packet).unwrap();
        prop_assert!(resolve_facts(&world_vk, &item.to_relay_payload()).is_err());
    }

    #[test]
    fn prop_malformed_payload_rejected_without_panic(
        world_key in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 0..96),
        now in any::<u64>(),
    ) {
        prop_assert!(resolve_facts(&world_key, &payload).is_err());
        prop_assert!(resolve_with_facts(&world_key, &payload, now).is_err());
    }
}
