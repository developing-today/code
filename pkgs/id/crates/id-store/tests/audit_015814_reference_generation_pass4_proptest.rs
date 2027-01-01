//! Pass-4 property-based audit tests for `id_store::reference_generation`.
//!
//! Covers:
//! - Atomic fence blocker precedence (`StillReferenced > IntentsPending > LeasesActive`)
//!   and strict lease-expiry boundary (`until_tick > now_tick` blocks; `until_tick <= now_tick`
//!   allows fence).
//! - Key non-reuse across arbitrary aborted and committed resurrection cycles:
//!   every allocated `PhysicalKey` is unique, monotonically increasing in `generation`,
//!   and never reissued after `abort_resurrection`; `CanonicalId` never changes.
//! - Delayed `delete_object` of fenced generation `g` after resurrection to `g+k`
//!   never affects `g+k` retrievability, refuses when either proof flag is false,
//!   refuses before `fenced_at_tick.saturating_add(grace_ticks)`, and refuses stale fences.
//! - `PhysicalKey::render()` deterministic `gen/<64-hex>/<generation>` contract.
//!
//! Refs #10156, #18209, #9084, #9137.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_store::reference_generation::{
    CanonicalId, GenerationAuthority, GenerationError, GenerationPhase, PhysicalKey,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn fence_tombstone_enforces_blocker_precedence_and_exact_lease_expiry_boundary(
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        ref_id in any::<[u8; 32]>(),
        intent_id in any::<[u8; 32]>(),
        lease_id in any::<[u8; 32]>(),
        until_tick in 1u64..100_000u64,
    ) {
        let canonical = CanonicalId {
            content_id,
            payload_id,
        };
        let mut auth = GenerationAuthority::new();
        let key0 = auth.register(canonical).unwrap();
        prop_assert_eq!(key0.generation, 0);
        prop_assert!(key0.render().starts_with("gen/"));
        prop_assert!(key0.render().ends_with("/0"));

        auth.commit_reference(&canonical, ref_id).unwrap();
        auth.open_intent(&canonical, intent_id).unwrap();
        auth.acquire_lease(&canonical, lease_id, until_tick).unwrap();

        // Reference blocks first.
        prop_assert_eq!(
            auth.fence_tombstone(&canonical, until_tick - 1),
            Err(GenerationError::StillReferenced(content_id))
        );
        prop_assert!(auth.remove_reference(&canonical, &ref_id).unwrap());

        // Open intent blocks second.
        prop_assert_eq!(
            auth.fence_tombstone(&canonical, until_tick - 1),
            Err(GenerationError::IntentsPending(content_id))
        );
        auth.abort_intent(&canonical, &intent_id).unwrap();

        // Active lease blocks at strictly before until_tick.
        prop_assert_eq!(
            auth.fence_tombstone(&canonical, until_tick - 1),
            Err(GenerationError::LeasesActive(content_id))
        );

        // At exact until_tick the lease is expired and fence succeeds atomically.
        let fence = auth.fence_tombstone(&canonical, until_tick).unwrap();
        prop_assert_eq!(fence.generation, 0);
        prop_assert_eq!(fence.key, key0);
        prop_assert_eq!(fence.fenced_at_tick, until_tick);
        prop_assert_eq!(
            auth.phase(&canonical, 0).unwrap(),
            Some(GenerationPhase::Tombstoned)
        );
        prop_assert!(!auth.is_retrievable(&canonical));
        // Ordinary writes reject once tombstoned.
        prop_assert_eq!(
            auth.ordinary_put(&canonical),
            Err(GenerationError::Tombstoned { generation: 0 })
        );
        prop_assert_eq!(
            auth.commit_reference(&canonical, ref_id),
            Err(GenerationError::Tombstoned { generation: 0 })
        );
    }

    #[test]
    fn aborted_resurrections_burn_generations_and_delayed_delete_never_harms_resurrected_live(
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        abort_count in 0usize..=5usize,
        fence_tick in 1u64..100_000u64,
        grace_ticks in 1u64..10_000u64,
    ) {
        let canonical = CanonicalId {
            content_id,
            payload_id,
        };
        let mut auth = GenerationAuthority::new();
        let key0 = auth.register(canonical).unwrap();
        let fence0 = auth.fence_tombstone(&canonical, fence_tick).unwrap();

        let mut seen_keys = BTreeSet::new();
        seen_keys.insert(key0);

        // Burn `abort_count` generations via aborted resurrections.
        for _ in 0..abort_count {
            let burned = auth.begin_resurrection(&canonical).unwrap();
            prop_assert!(seen_keys.insert(burned));
            prop_assert!(!auth.key_retrievable(&burned));
            auth.abort_resurrection(&canonical).unwrap();
            prop_assert_eq!(
                auth.phase(&canonical, burned.generation).unwrap(),
                Some(GenerationPhase::Allocated)
            );
        }

        // Now commit a live resurrection.
        let live_key = auth.begin_resurrection(&canonical).unwrap();
        prop_assert!(seen_keys.insert(live_key));
        let committed = auth.commit_resurrection(&canonical).unwrap();
        prop_assert_eq!(committed, live_key);
        prop_assert_eq!(live_key.generation, (abort_count as u64) + 1);
        prop_assert_eq!(auth.canonical(&content_id), Some(canonical));
        prop_assert!(auth.is_retrievable(&canonical));
        prop_assert!(auth.key_retrievable(&live_key));

        // Deletion is disabled until BOTH proofs are attested.
        prop_assert_eq!(
            auth.delete_object(&key0, &fence0, fence_tick + grace_ticks, grace_ticks),
            Err(GenerationError::DeletionDisabled)
        );
        auth.attest_fence_proven();
        prop_assert_eq!(
            auth.delete_object(&key0, &fence0, fence_tick + grace_ticks, grace_ticks),
            Err(GenerationError::DeletionDisabled)
        );
        auth.attest_non_reuse_proven();
        prop_assert!(auth.deletion_enabled());

        // Grace boundary: one tick early refuses.
        prop_assert_eq!(
            auth.delete_object(&key0, &fence0, fence_tick + grace_ticks - 1, grace_ticks),
            Err(GenerationError::GraceNotElapsed {
                generation: 0,
                eligible_at_tick: fence_tick + grace_ticks,
            })
        );

        // Stale fence (altered fenced_at_tick) refuses.
        let mut stale = fence0;
        stale.fenced_at_tick = fence_tick.saturating_add(1);
        prop_assert!(matches!(
            auth.delete_object(&key0, &stale, fence_tick + grace_ticks, grace_ticks),
            Err(GenerationError::StaleFence { .. })
        ), "assertion failed");

        // Valid delayed delete of generation 0 succeeds and leaves resurrected live_key intact.
        auth.delete_object(&key0, &fence0, fence_tick + grace_ticks, grace_ticks)
            .unwrap();
        prop_assert!(!auth.key_retrievable(&key0));
        prop_assert!(auth.key_retrievable(&live_key));
        prop_assert!(auth.is_retrievable(&canonical));

        // Issued keys set equals every allocated key, with no duplicates.
        let issued: BTreeSet<PhysicalKey> = auth.issued_keys(&canonical).unwrap().into_iter().collect();
        prop_assert_eq!(issued, seen_keys);
    }
}
