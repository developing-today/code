//! Cross-module property-based tests for the `id-sync` pkarr announcement and
//! world-facts publication/resolution pipeline (`announcement`,
//! `announcement_pkarr`, `world_facts_pkarr`, and `discovery_join`).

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
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{resolve_facts, resolve_with_facts};
use proptest::prelude::*;

const BASE_ISSUED: u64 = 1_763_500_000;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes.fill(seed.wrapping_add(41));
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(17).wrapping_add(9);
    SigningKey::from_bytes(&bytes)
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_persistence_policy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
    ]
}

fn make_announcement(
    world_key: &SigningKey,
    node_key: &SigningKey,
    occupancy: Occupancy,
) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "harbor-pkarr".to_owned(),
        description: "pkarr world facts pipeline proptest".to_owned(),
        subject: Subject::Endpoint {
            node_id: node_key.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy,
        tags: vec!["pkarr".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

fn make_signed_facts(
    operator_key: &SigningKey,
    epoch: u64,
    policy: PersistencePolicy,
) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor-pkarr".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator_key.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: policy,
            platform_digest: "00".repeat(32),
            issued_at: BASE_ISSUED,
            expires_at: None,
        },
        operator_key,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_publish_with_facts_roundtrips_and_verifies_facts_state(
        world_seed in 1u8..=40u8,
        node_seed in 41u8..=80u8,
        op_seed in 81u8..=120u8,
        epoch in 1u64..=500u64,
        offset_secs in 1u64..=3_600u64,
        occupancy in arb_occupancy(),
        policy in arb_persistence_policy(),
    ) {
        let world_key = key_from_seed(world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_key = key_from_seed(node_seed);
        let op_key = key_from_seed(op_seed);

        let ann = make_announcement(&world_key, &node_key, occupancy);
        let facts = make_signed_facts(&op_key, epoch, policy);

        let mut publisher =
            Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).expect("publisher");
        let item = publisher
            .publish_with_facts(&ann, &facts, BASE_ISSUED * 1_000_000)
            .expect("publish_with_facts");
        let relay_payload = item.to_relay_payload();

        // Relay payload round-trips and verifies against world_id.
        let decoded_item = PkarrItem::from_relay_payload(&relay_payload).expect("decode item");
        prop_assert_eq!(decoded_item.timestamp_us, item.timestamp_us);
        prop_assert!(decoded_item.verify(&world_id).is_ok());

        let now = BASE_ISSUED + offset_secs;
        let (signed_ann, resolved_facts) =
            resolve_with_facts(&world_id, &relay_payload, now).expect("resolve_with_facts");
        prop_assert_eq!(signed_ann.announcement.world_id, world_id);
        prop_assert_eq!(signed_ann.announcement.occupancy, occupancy);
        prop_assert_eq!(
            signed_ann.announcement.facts_hash,
            Some(facts.facts.digest_bytes())
        );

        let got_facts = resolved_facts.expect("facts record present");
        prop_assert_eq!(got_facts.facts.epoch, epoch);
        // facts_state now takes 2 args (discovery_join.rs:146) and Verified
        // is a tuple variant carrying the verified record (discovery_join.rs:110).
        prop_assert_eq!(
            &facts_state(&signed_ann.announcement, Some(&got_facts)),
            &FactsState::Verified(got_facts.clone())
        );

        // Resolving past expiry must fail closed.
        let expired_now = signed_ann.announcement.expires_at;
        prop_assert!(resolve(&world_id, &relay_payload, expired_now).is_err());
    }

    #[test]
    fn prop_publish_without_facts_resolves_none_and_rejects_tamper(
        world_seed in 1u8..=40u8,
        wrong_seed in 41u8..=80u8,
        node_seed in 81u8..=120u8,
        occupancy in arb_occupancy(),
        flip_idx in 0usize..=63usize,
    ) {
        let world_key = key_from_seed(world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let wrong_id = key_from_seed(wrong_seed).verifying_key().to_bytes();
        let node_key = key_from_seed(node_seed);

        let ann = make_announcement(&world_key, &node_key, occupancy);
        let mut publisher =
            Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).expect("publisher");
        let item = publisher
            .publish(&ann, BASE_ISSUED * 1_000_000)
            .expect("publish");
        let payload = item.to_relay_payload();

        let (signed_ann, maybe_facts) =
            resolve_with_facts(&world_id, &payload, BASE_ISSUED + 30).expect("resolve");
        prop_assert_eq!(signed_ann.announcement.facts_hash, None);
        prop_assert!(maybe_facts.is_none());
        prop_assert!(resolve_facts(&world_id, &payload).expect("resolve_facts").is_none());

        // Wrong world_id fails verification.
        prop_assert!(resolve(&wrong_id, &payload, BASE_ISSUED + 30).is_err());

        // Flipping a signature byte fails verification.
        let mut tampered = payload;
        tampered[flip_idx] ^= 0x01;
        prop_assert!(resolve(&world_id, &tampered, BASE_ISSUED + 30).is_err());
    }

    #[test]
    fn prop_publish_with_mismatched_facts_hash_refuses_and_z32_is_deterministic(
        world_seed in 1u8..=40u8,
        node_seed in 41u8..=80u8,
        op_seed in 81u8..=120u8,
        wrong_hash in any::<[u8; 32]>(),
    ) {
        let world_key = key_from_seed(world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_key = key_from_seed(node_seed);
        let op_key = key_from_seed(op_seed);

        let facts = make_signed_facts(&op_key, 1, PersistencePolicy::LocalDurable);
        prop_assume!(wrong_hash != facts.facts.digest_bytes());

        let mut ann = make_announcement(&world_key, &node_key, Occupancy::HasRoom);
        ann.facts_hash = Some(wrong_hash);

        let mut publisher =
            Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).expect("publisher");
        let res = publisher.publish_with_facts(&ann, &facts, BASE_ISSUED * 1_000_000);
        prop_assert!(res.is_err());

        // z32_encode of a 32-byte key is deterministic and always 52 ASCII characters.
        let z1 = z32_encode(&world_id);
        let z2 = z32_encode(&world_id);
        prop_assert_eq!(&z1, &z2);
        prop_assert_eq!(z1.len(), 52);
        prop_assert!(z1.is_ascii());
    }
}
