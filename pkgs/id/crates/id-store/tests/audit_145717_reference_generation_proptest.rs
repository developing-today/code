#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::reference_generation::{
    CanonicalId, GenerationAuthority, GenerationError, GenerationPhase,
};
use proptest::prelude::*;

fn canonical(content_byte: u8, payload_byte: u8) -> CanonicalId {
    CanonicalId {
        content_id: [content_byte; 32],
        payload_id: [payload_byte; 32],
    }
}

proptest! {
    #[test]
    fn prop_fence_blocked_by_refs_intents_and_active_leases_then_atomic_tombstone(
        content_byte in any::<u8>(),
        payload_byte in any::<u8>(),
        lease_until in 1u64..10_000,
    ) {
        let mut auth = GenerationAuthority::new();
        let id = canonical(content_byte, payload_byte);
        let key0 = auth.register(id).unwrap();
        prop_assert_eq!(key0.generation, 0);
        prop_assert!(auth.is_retrievable(&id));
        prop_assert!(auth.key_retrievable(&key0));

        let ref_id = [0x11; 32];
        let intent_id = [0x22; 32];
        let lease_id = [0x33; 32];

        auth.commit_reference(&id, ref_id).unwrap();
        prop_assert_eq!(
            auth.fence_tombstone(&id, lease_until).unwrap_err(),
            GenerationError::StillReferenced(id.content_id)
        );
        prop_assert!(auth.remove_reference(&id, &ref_id).unwrap());

        auth.open_intent(&id, intent_id).unwrap();
        prop_assert_eq!(
            auth.fence_tombstone(&id, lease_until).unwrap_err(),
            GenerationError::IntentsPending(id.content_id)
        );
        auth.abort_intent(&id, &intent_id).unwrap();

        auth.acquire_lease(&id, lease_id, lease_until).unwrap();
        prop_assert_eq!(
            auth.fence_tombstone(&id, lease_until - 1).unwrap_err(),
            GenerationError::LeasesActive(id.content_id)
        );

        let fence = auth.fence_tombstone(&id, lease_until).unwrap();
        prop_assert_eq!(fence.generation, 0);
        prop_assert_eq!(fence.key, key0);
        prop_assert_eq!(auth.phase(&id, 0).unwrap(), Some(GenerationPhase::Tombstoned));
        prop_assert!(!auth.is_retrievable(&id));
        prop_assert!(auth.key_retrievable(&key0));

        prop_assert_eq!(
            auth.ordinary_put(&id).unwrap_err(),
            GenerationError::Tombstoned { generation: 0 }
        );
        prop_assert_eq!(
            auth.open_intent(&id, [0x44; 32]).unwrap_err(),
            GenerationError::Tombstoned { generation: 0 }
        );
        prop_assert_eq!(
            auth.commit_reference(&id, [0x55; 32]).unwrap_err(),
            GenerationError::Tombstoned { generation: 0 }
        );
        prop_assert_eq!(
            auth.acquire_lease(&id, [0x66; 32], lease_until + 10).unwrap_err(),
            GenerationError::Tombstoned { generation: 0 }
        );
    }

    #[test]
    fn prop_resurrection_aborts_burn_keys_and_never_reuse_physical_keys(
        content_byte in any::<u8>(),
        payload_byte in any::<u8>(),
        aborts in 0u64..=5,
    ) {
        let mut auth = GenerationAuthority::new();
        let id = canonical(content_byte, payload_byte);
        let key0 = auth.register(id).unwrap();
        auth.fence_tombstone(&id, 10).unwrap();

        for expected_gen in 1..=aborts {
            let burned = auth.begin_resurrection(&id).unwrap();
            prop_assert_eq!(burned.generation, expected_gen);
            prop_assert!(!auth.key_retrievable(&burned));
            prop_assert_eq!(
                auth.phase(&id, expected_gen).unwrap(),
                Some(GenerationPhase::Allocated)
            );
            auth.abort_resurrection(&id).unwrap();
        }

        let live_alloc = auth.begin_resurrection(&id).unwrap();
        prop_assert_eq!(live_alloc.generation, aborts + 1);
        let committed = auth.commit_resurrection(&id).unwrap();
        prop_assert_eq!(committed, live_alloc);
        prop_assert_ne!(committed, key0);
        prop_assert!(committed.render().starts_with("gen/"));
        prop_assert_eq!(auth.canonical(&id.content_id), Some(id));
        prop_assert_eq!(auth.current_generation(&id).unwrap(), aborts + 1);
        prop_assert_eq!(auth.current_key(&id).unwrap(), committed);
        prop_assert!(auth.is_retrievable(&id));

        let issued = auth.issued_keys(&id).unwrap();
        prop_assert_eq!(issued.len(), usize::try_from(aborts + 2).unwrap());
    }

    #[test]
    fn prop_delete_object_gates_on_both_proofs_grace_period_and_exact_fence(
        content_byte in any::<u8>(),
        payload_byte in any::<u8>(),
        fenced_tick in 1u64..5_000,
        grace_ticks in 1u64..500,
    ) {
        let mut auth = GenerationAuthority::new();
        let id = canonical(content_byte, payload_byte);
        let key0 = auth.register(id).unwrap();
        let fence0 = auth.fence_tombstone(&id, fenced_tick).unwrap();

        auth.begin_resurrection(&id).unwrap();
        let key1 = auth.commit_resurrection(&id).unwrap();

        prop_assert!(!auth.deletion_enabled());
        prop_assert_eq!(
            auth.delete_object(&key0, &fence0, fenced_tick + grace_ticks, grace_ticks)
                .unwrap_err(),
            GenerationError::DeletionDisabled
        );

        auth.attest_fence_proven();
        prop_assert!(!auth.deletion_enabled());
        prop_assert_eq!(
            auth.delete_object(&key0, &fence0, fenced_tick + grace_ticks, grace_ticks)
                .unwrap_err(),
            GenerationError::DeletionDisabled
        );

        auth.attest_non_reuse_proven();
        prop_assert!(auth.deletion_enabled());

        let mut stale = fence0;
        stale.fenced_at_tick = fenced_tick.wrapping_add(1);
        prop_assert!(matches!(
            auth.delete_object(&key0, &stale, fenced_tick + grace_ticks, grace_ticks),
            Err(GenerationError::StaleFence { .. })
        ), "expected GenerationError::StaleFence");

        prop_assert_eq!(
            auth.delete_object(&key0, &fence0, fenced_tick + grace_ticks - 1, grace_ticks)
                .unwrap_err(),
            GenerationError::GraceNotElapsed {
                generation: 0,
                eligible_at_tick: fenced_tick + grace_ticks,
            }
        );

        auth.delete_object(&key0, &fence0, fenced_tick + grace_ticks, grace_ticks)
            .unwrap();
        prop_assert_eq!(auth.phase(&id, 0).unwrap(), Some(GenerationPhase::Deleted));
        prop_assert!(!auth.key_retrievable(&key0));
        prop_assert!(auth.key_retrievable(&key1));
        prop_assert!(auth.is_retrievable(&id));
    }
}
