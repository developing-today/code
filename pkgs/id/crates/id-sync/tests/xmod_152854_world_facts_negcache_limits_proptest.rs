//! Cross-module property-based tests for `world_facts_pkarr`, `negative_cache`,
//! and `serving_limits` (run 20261223-152854).
//!
//! Verifies signed pkarr world-facts round-trip and tamper fail-closed behavior,
//! bounded LRU/TTL invariants in `NegativeResolutionCache`, and clamping,
//! validation, pagination, and rate/aggregate recovery in `serving_limits`.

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
use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::serving_limits::{
    LimitsError, OwnerAggregateLimits, RATE_WINDOW_MS, ServingGate, ServingRefusal,
    ShareServingLimits, plan_fetch,
};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

const ISSUED: u64 = 1_763_500_000;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_world_facts_pkarr_roundtrip_and_tamper_fail_closed(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        epoch in 1_u64..1_000,
        flip_idx in 0_usize..1024,
        flip_mask in 1_u8..=255,
    ) {
        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");

        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let op_sk = SigningKey::from_bytes(&op_seed);
        let node_sk = SigningKey::from_bytes(&node_seed);

        let announcement = Announcement {
            world_id: world_vk,
            name: "harbor".to_owned(),
            description: "property test world".to_owned(),
            subject: Subject::Endpoint {
                node_id: node_sk.verifying_key().to_bytes(),
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["prop".to_owned()],
            visibility: Visibility::Listed,
            issued_at: 0,
            expires_at: 1,
            seq: 0,
            facts_hash: None,
        };

        let record = SignedWorldFacts::sign(
            WorldFacts {
                format_version: WORLD_FACTS_FORMAT_VERSION,
                hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
                world: "harbor".to_owned(),
                operator: ProviderIdentity::from_verifying_key(&op_sk.verifying_key()),
                epoch,
                ruleset: "harbor-rules".to_owned(),
                exercised_capabilities: vec!["chat.say".to_owned()],
                persistence_policy: PersistencePolicy::LocalDurable,
                platform_digest: "00".repeat(32),
                issued_at: ISSUED,
                expires_at: None,
            },
            &op_sk,
        );

        let mut publisher = Publisher::new(world_sk, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&announcement, &record, ISSUED * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();

        let records = facts_records(&item.dns_packet, &world_vk).unwrap();
        prop_assert_eq!(records.len(), 1);

        let (signed, facts) = resolve_with_facts(&world_vk, &payload, ISSUED + 30).unwrap();
        let resolved_facts = facts.expect("published facts record must resolve");
        prop_assert_eq!(&resolved_facts, &record);
        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        prop_assert!(matches!(
            facts_state(&signed.announcement, Some(&resolved_facts)),
            FactsState::Verified(_)
        ));

        // Tampering any byte of the relay payload must fail closed.
        let mut tampered = payload.clone();
        let pos = flip_idx % tampered.len();
        tampered[pos] ^= flip_mask;
        prop_assert!(resolve_facts(&world_vk, &tampered).is_err());

        // Verifying under a distinct world key must fail closed.
        let mut wrong_seed = world_seed;
        wrong_seed[0] ^= 0x01;
        let wrong_vk = SigningKey::from_bytes(&wrong_seed).verifying_key().to_bytes();
        if wrong_vk != world_vk {
            prop_assert!(resolve_facts(&wrong_vk, &payload).is_err());
        }
    }

    #[test]
    fn prop_negative_cache_ttl_zero_expiry_and_budget_bound(
        ops in prop::collection::vec((any::<[u8; 32]>(), 0_u64..120, 0_u64..200), 1..40),
    ) {
        let mut cache = NegativeResolutionCache::new();
        for (key, ttl, base_now) in ops {
            cache.insert(key, base_now, ttl);
            prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);
            if ttl == 0 {
                prop_assert!(!cache.contains(&key, base_now));
            } else {
                prop_assert!(cache.contains(&key, base_now));
                let expiry = base_now.saturating_add(ttl);
                prop_assert!(!cache.contains(&key, expiry));
            }
        }
    }

    #[test]
    fn prop_serving_limits_clamping_validation_and_plan_fetch_coverage(
        object_sizes in prop::collection::vec(1_u64..512, 0..32),
        ceil_objs in 1_u64..16,
        ceil_bytes in 512_u64..4096,
        ceil_rpm in 1_u32..120,
        tuned_objs in 1_u64..32,
        tuned_bytes in 512_u64..8192,
        tuned_rpm in 1_u32..240,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: ceil_objs,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: tuned_objs,
            max_bytes_per_fetch: tuned_bytes,
            max_requests_per_minute: tuned_rpm,
        };
        prop_assert!(ceilings.validate().is_ok());
        prop_assert!(tuned.validate().is_ok());

        let eff = ShareServingLimits::effective(Some(&tuned), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);

        let zero_limits = ShareServingLimits {
            max_objects_per_fetch: 0,
            ..ceilings
        };
        prop_assert!(matches!(zero_limits.validate(), Err(LimitsError::Zero(_))));

        // Paginating with plan_fetch covers every object in order without overlap.
        let mut cursor = 0_u64;
        let mut total_objs = 0_u64;
        let mut total_bytes = 0_u64;
        while (cursor as usize) < object_sizes.len() {
            let page = plan_fetch(&object_sizes, cursor, &eff);
            prop_assert_eq!(page.start, cursor);
            prop_assert!(page.objects >= 1);
            prop_assert!(page.objects <= eff.max_objects_per_fetch);
            prop_assert!(page.bytes <= eff.max_bytes_per_fetch);
            total_objs += page.objects;
            total_bytes += page.bytes;
            match page.resume_from {
                Some(next) => {
                    prop_assert_eq!(next, cursor + page.objects);
                    cursor = next;
                }
                None => break,
            }
        }
        prop_assert_eq!(total_objs, object_sizes.len() as u64);
        prop_assert_eq!(total_bytes, object_sizes.iter().sum::<u64>());
    }

    #[test]
    fn prop_serving_gate_owner_aggregate_and_prune_recovers(
        window_ms in 10_000_u64..120_000,
    ) {
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 2,
            max_bytes_per_fetch: 1024,
            max_requests_per_minute: 10,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 2,
            max_bytes_per_window: 1024,
            window_ms,
            max_concurrent_fetches: 2,
        };
        prop_assert!(owner_limits.validate().is_ok());

        let mut gate = ServingGate::new(owner_limits);
        let sizes = [100_u64, 100_u64];
        let now = 1_000_u64;

        prop_assert!(
            gate.serve_fetch("owner-1", "share-a", "reader-1", &sizes, 0, &share_limits, now)
                .is_ok()
        );
        prop_assert_eq!(
            gate.serve_fetch("owner-1", "share-b", "reader-2", &sizes, 0, &share_limits, now),
            Err(ServingRefusal::OwnerAggregateExceeded)
        );

        let later = now + window_ms.max(RATE_WINDOW_MS) + 1;
        gate.prune(later);
        prop_assert!(
            gate.serve_fetch("owner-1", "share-b", "reader-2", &sizes, 0, &share_limits, later)
                .is_ok()
        );
    }
}
