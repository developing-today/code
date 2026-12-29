//! Property-based tests for `id_store::reference_generation` atomic fence,
//! non-reuse key monotonicity, resurrection isolation, and grace-period
//! deletion guards (Refs #18209, #10156, #9137, #9084, #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_store::reference_generation::{
    CanonicalId, GenerationAuthority, GenerationError, GenerationPhase, PhysicalKey,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

fn arb_canonical() -> impl Strategy<Value = CanonicalId> {
    (arb_id(), arb_id()).prop_map(|(content_id, payload_id)| CanonicalId {
        content_id,
        payload_id,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn resurrection_and_abort_sequences_never_reuse_physical_keys(
        canonical in arb_canonical(),
        steps in prop::collection::vec(any::<bool>(), 1..16),
        base_tick in 0u64..10_000,
    ) {
        let mut auth = GenerationAuthority::new();
        let k0 = auth.register(canonical).expect("register");
        prop_assert_eq!(auth.canonical(&canonical.content_id), Some(canonical));
        prop_assert_eq!(auth.current_generation(&canonical).expect("gen"), 0);
        prop_assert_eq!(auth.current_key(&canonical).expect("key"), k0);
        prop_assert!(auth.is_retrievable(&canonical));
        prop_assert!(auth.key_retrievable(&k0));
        prop_assert!(k0.render().starts_with("gen/"));

        let mut seen_keys: BTreeSet<PhysicalKey> = BTreeSet::new();
        seen_keys.insert(k0);
        let mut tick = base_tick;

        // Fence initial generation so resurrections can proceed.
        let mut last_fence = auth.fence_tombstone(&canonical, tick).expect("fence g0");
        prop_assert_eq!(
            auth.phase(&canonical, last_fence.generation).expect("phase"),
            Some(GenerationPhase::Tombstoned)
        );
        prop_assert!(matches!(
            auth.ordinary_put(&canonical),
            Err(GenerationError::Tombstoned { .. })
        ), "expected Tombstoned");

        for commit in steps {
            let allocated = auth.begin_resurrection(&canonical).expect("begin resurrection");
            prop_assert!(seen_keys.insert(allocated), "physical key was reused");
            prop_assert_eq!(
                auth.phase(&canonical, allocated.generation).expect("phase"),
                Some(GenerationPhase::Allocated)
            );
            prop_assert!(!auth.key_retrievable(&allocated));

            if commit {
                let live_key = auth.commit_resurrection(&canonical).expect("commit resurrection");
                prop_assert_eq!(live_key, allocated);
                prop_assert_eq!(auth.current_key(&canonical).expect("cur key"), live_key);
                prop_assert!(auth.is_retrievable(&canonical));
                prop_assert!(auth.key_retrievable(&live_key));

                tick = tick.saturating_add(1);
                last_fence = auth.fence_tombstone(&canonical, tick).expect("re-fence");
            } else {
                auth.abort_resurrection(&canonical).expect("abort resurrection");
                prop_assert!(!auth.key_retrievable(&allocated));
            }
        }

        let issued = auth.issued_keys(&canonical).expect("issued keys");
        prop_assert_eq!(issued.len(), seen_keys.len());
        for k in &seen_keys {
            prop_assert!(issued.contains(k));
        }
    }

    #[test]
    fn references_intents_and_unexpired_leases_block_fencing(
        canonical in arb_canonical(),
        ref_id in arb_id(),
        intent_id in arb_id(),
        lease_id in arb_id(),
        now_tick in 1u64..10_000,
        lease_margin in 1u64..1_000,
    ) {
        let mut auth = GenerationAuthority::new();
        auth.register(canonical).expect("register");

        // Reference blocks fence.
        auth.commit_reference(&canonical, ref_id).expect("commit ref");
        prop_assert!(matches!(
            auth.fence_tombstone(&canonical, now_tick),
            Err(GenerationError::StillReferenced(id)) if id == canonical.content_id
        ));
        prop_assert!(auth.remove_reference(&canonical, &ref_id).expect("remove ref"));

        // Open intent blocks fence.
        auth.open_intent(&canonical, intent_id).expect("open intent");
        prop_assert!(matches!(
            auth.fence_tombstone(&canonical, now_tick),
            Err(GenerationError::IntentsPending(id)) if id == canonical.content_id
        ));
        auth.abort_intent(&canonical, &intent_id).expect("abort intent");

        // Lease valid strictly before until_tick blocks fence at now_tick < until_tick.
        let until_tick = now_tick.saturating_add(lease_margin);
        auth.acquire_lease(&canonical, lease_id, until_tick).expect("acquire lease");
        prop_assert!(matches!(
            auth.fence_tombstone(&canonical, now_tick),
            Err(GenerationError::LeasesActive(id)) if id == canonical.content_id
        ));

        // At now_tick == until_tick, lease is expired and fence succeeds.
        let fence = auth.fence_tombstone(&canonical, until_tick).expect("fence after lease expiry");
        prop_assert_eq!(fence.fenced_at_tick, until_tick);
        prop_assert_eq!(fence.generation, 0);
    }

    #[test]
    fn delayed_delete_of_fenced_generation_respects_attestations_grace_and_isolates_resurrection(
        canonical in arb_canonical(),
        fenced_tick in 0u64..100_000,
        grace_ticks in 1u64..10_000,
        short_delta in 1u64..10_000,
    ) {
        let mut auth = GenerationAuthority::new();
        let k0 = auth.register(canonical).expect("register");
        let fence0 = auth.fence_tombstone(&canonical, fenced_tick).expect("fence g0");

        // Resurrect g1 before g0 is physically deleted.
        let k1 = auth.begin_resurrection(&canonical).expect("begin g1");
        auth.commit_resurrection(&canonical).expect("commit g1");
        prop_assert_ne!(k0, k1);

        // Deletion must be disabled until both proofs are attested.
        prop_assert!(!auth.deletion_enabled());
        prop_assert!(matches!(
            auth.delete_object(&k0, &fence0, fenced_tick.saturating_add(grace_ticks), grace_ticks),
            Err(GenerationError::DeletionDisabled)
        ));
        auth.attest_fence_proven();
        prop_assert!(!auth.deletion_enabled());
        auth.attest_non_reuse_proven();
        prop_assert!(auth.deletion_enabled());

        // Before grace period elapses, delete refuses with GraceNotElapsed.
        let eligible = fenced_tick.saturating_add(grace_ticks);
        let early_tick = eligible.saturating_sub(short_delta.min(grace_ticks));
        if early_tick < eligible {
            prop_assert!(matches!(
                auth.delete_object(&k0, &fence0, early_tick, grace_ticks),
                Err(GenerationError::GraceNotElapsed { generation: 0, eligible_at_tick })
                    if eligible_at_tick == eligible
            ), "expected GraceNotElapsed");
        }

        // Once grace elapses, deleting g0 succeeds and leaves resurrected g1 live & retrievable.
        auth.delete_object(&k0, &fence0, eligible, grace_ticks).expect("delete g0");
        prop_assert_eq!(auth.phase(&canonical, 0).expect("p0"), Some(GenerationPhase::Deleted));
        prop_assert!(!auth.key_retrievable(&k0));
        prop_assert_eq!(auth.phase(&canonical, 1).expect("p1"), Some(GenerationPhase::Live));
        prop_assert!(auth.key_retrievable(&k1));
        prop_assert!(auth.is_retrievable(&canonical));
    }
}
