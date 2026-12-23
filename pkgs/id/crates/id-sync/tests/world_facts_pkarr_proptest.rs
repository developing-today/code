//! Property-based tests for `id_sync::world_facts_pkarr` (#18843 step 3b).
//!
//! Covers:
//! - Round-trip `Publisher::publish_with_facts` -> `resolve_with_facts` /
//!   `resolve_facts` / `announcement_pkarr::resolve` across arbitrary keys,
//!   epochs, and timestamps within TTL.
//! - Absent-facts publish (`Publisher::publish`) resolving to `Ok(None)` via
//!   `resolve_facts` and `(signed, None)` via `resolve_with_facts`.
//! - Fail-closed rejection under wrong `world_key`, single-bit payload tamper,
//!   expired `now`, and arbitrary truncated/garbage relay payloads.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{self, DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{resolve_facts, resolve_with_facts};
use proptest::prelude::*;

fn make_announcement(world_key: &SigningKey, node_seed: [u8; 32]) -> Announcement {
    let node = SigningKey::from_bytes(&node_seed);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: "a quiet test world".to_owned(),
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

fn make_facts(op_seed: [u8; 32], epoch: u64, issued_at: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&op_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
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
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `publish_with_facts` round-trips cleanly through `resolve_with_facts`,
    /// `resolve_facts`, and plain `announcement_pkarr::resolve`, and renders
    /// `FactsState::Verified` in the join plan.
    #[test]
    fn prop_publish_with_facts_round_trip_verifies(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        issued_sec in 1_000_000u64..2_000_000_000,
        offset_sec in 0u64..DEFAULT_LIFETIME_SECONDS,
        epoch in 1u64..100_000,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let fields = make_announcement(&world_sk, node_seed);
        let record = make_facts(op_seed, epoch, issued_sec);

        let mut publisher = Publisher::new(world_sk, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&fields, &record, issued_sec * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();
        let now = issued_sec + offset_sec;

        let (signed, facts_opt) = resolve_with_facts(&world_vk, &payload, now).unwrap();
        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        let resolved_facts = facts_opt.unwrap();
        prop_assert_eq!(&resolved_facts, &record);
        prop_assert!(matches!(
            facts_state(&signed.announcement, Some(&resolved_facts)),
            FactsState::Verified(_)
        ));

        // Standalone `resolve_facts` and plain `announcement_pkarr::resolve` agree.
        prop_assert_eq!(resolve_facts(&world_vk, &payload).unwrap(), Some(record));
        prop_assert_eq!(
            announcement_pkarr::resolve(&world_vk, &payload, now).unwrap(),
            signed
        );
    }

    /// A packet published without facts resolves to `Ok(None)` in `resolve_facts`
    /// and `(signed, None)` with `FactsState::Absent` in `resolve_with_facts`.
    #[test]
    fn prop_publish_without_facts_resolves_none(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        issued_sec in 1_000_000u64..2_000_000_000,
        offset_sec in 0u64..DEFAULT_LIFETIME_SECONDS,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let fields = make_announcement(&world_sk, node_seed);

        let mut publisher = Publisher::new(world_sk, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher.publish(&fields, issued_sec * 1_000_000).unwrap();
        let payload = item.to_relay_payload();
        let now = issued_sec + offset_sec;

        let (signed, facts_opt) = resolve_with_facts(&world_vk, &payload, now).unwrap();
        prop_assert_eq!(facts_opt, None);
        prop_assert_eq!(resolve_facts(&world_vk, &payload).unwrap(), None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));
    }

    /// Wrong world key, single-bit payload tamper, or expired `now` always fails
    /// closed without panicking.
    #[test]
    fn prop_wrong_key_tamper_and_expiry_refused(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        issued_sec in 1_000_000u64..2_000_000_000,
        flip_idx in 0usize..1024,
        flip_bit in 0u8..8,
        expire_extra in 0u64..10_000,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let other_vk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        prop_assume!(world_vk != other_vk);

        let fields = make_announcement(&world_sk, node_seed);
        let record = make_facts(op_seed, 1, issued_sec);

        let mut publisher = Publisher::new(world_sk, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&fields, &record, issued_sec * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();
        let now = issued_sec + 1;

        // Wrong world key is rejected by both resolvers.
        prop_assert!(resolve_facts(&other_vk, &payload).is_err());
        prop_assert!(resolve_with_facts(&other_vk, &payload, now).is_err());

        // Single-bit flip anywhere in the relay payload is rejected.
        let mut tampered = payload.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 1u8 << flip_bit;
        prop_assert!(resolve_facts(&world_vk, &tampered).is_err());
        prop_assert!(resolve_with_facts(&world_vk, &tampered, now).is_err());

        // Expired `now` (>= issued_sec + DEFAULT_LIFETIME_SECONDS) fails resolve_with_facts.
        let expired_now = issued_sec
            .saturating_add(DEFAULT_LIFETIME_SECONDS)
            .saturating_add(expire_extra);
        prop_assert!(resolve_with_facts(&world_vk, &payload, expired_now).is_err());
    }

    /// Arbitrary garbage or truncated relay payloads never panic.
    #[test]
    fn prop_garbage_payload_never_panics(
        world_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..256),
        now in any::<u64>(),
    ) {
        let world_vk = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        let _ = resolve_facts(&world_vk, &payload);
        let _ = resolve_with_facts(&world_vk, &payload, now);
    }
}
