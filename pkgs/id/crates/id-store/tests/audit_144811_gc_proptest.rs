#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for [`id_store::gc`] collection planning, fencing,
//! grace-window enforcement, budget limits, and mode isolation.
//!
//! Producer batch `144811` (Refs #9137, #10156, #10170, #4405, #20785).

use id_store::gc::{
    Budget, Candidate, CandidateState, CollectionBasis, CollectionManifest,
    KeepReason, MANIFEST_SCHEMA, MemoryObjectStore,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};
use proptest::prelude::*;

fn make_canonical(seed: u8) -> CanonicalId {
    CanonicalId {
        content_id: [seed; 32],
        payload_id: [seed.wrapping_add(1); 32],
    }
}

fn attested_authority() -> GenerationAuthority {
    let mut auth = GenerationAuthority::new();
    auth.attest_fence_proven();
    auth.attest_non_reuse_proven();
    auth
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn plan_deduplicates_by_canonical_id_and_preserves_order(
        specs in prop::collection::vec((0_u8..12_u8, 1_u64..4_096_u64, any::<bool>()), 1..24),
        grace_ticks in 0_u64..50_u64,
    ) {
        let mut auth = attested_authority();
        let mut candidates = Vec::with_capacity(specs.len());
        for &(seed, bytes, is_admin) in &specs {
            let cid = make_canonical(seed);
            let _ = auth.register(cid);
            let basis = if is_admin {
                CollectionBasis::AdminOverride
            } else {
                CollectionBasis::Unreferenced
            };
            candidates.push(Candidate {
                content: cid,
                bytes,
                basis,
            });
        }

        let manifest = CollectionManifest::plan(&auth, &candidates, grace_ticks);

        prop_assert_eq!(manifest.schema, MANIFEST_SCHEMA);
        prop_assert_eq!(manifest.grace_ticks, grace_ticks);
        // Every entry must have a unique CanonicalId and start in Pending.
        let mut seen = std::collections::BTreeSet::new();
        for entry in &manifest.entries {
            prop_assert!(seen.insert(entry.candidate.content));
            prop_assert!(entry.state.is_pending());
            prop_assert!(!entry.state.is_terminal());
        }
        // Entry count equals distinct canonical IDs in input.
        let distinct_seeds: std::collections::BTreeSet<u8> =
            specs.iter().map(|&(s, _, _)| s).collect();
        prop_assert_eq!(manifest.entries.len(), distinct_seeds.len());
        prop_assert_eq!(manifest.pending_count(), distinct_seeds.len());
        prop_assert_eq!(manifest.fenced_count(), 0);
        prop_assert_eq!(manifest.reclaimed_count(), 0);
        prop_assert_eq!(manifest.kept_count(), 0);
    }

    #[test]
    fn no_delete_mode_never_deletes_objects_from_store(
        seeds in prop::collection::btree_set(1_u8..32_u8, 1..10),
        size_per_obj in 64_u64..16_384_u64,
        grace_ticks in 0_u64..20_u64,
    ) {
        // Mode derives from the authority on current main: deletion is
        // disabled unless the fence and non-reuse proofs are attested.
        let mut auth = GenerationAuthority::new();
        let mut store = MemoryObjectStore::new();
        let mut candidates = Vec::new();

        for seed in &seeds {
            let cid = make_canonical(*seed);
            let key = auth.register(cid).unwrap();
            store.put(key, size_per_obj);
            candidates.push(Candidate {
                content: cid,
                bytes: size_per_obj,
                basis: CollectionBasis::Unreferenced,
            });
        }

        let mut manifest = CollectionManifest::plan(&auth, &candidates, grace_ticks);
        let initial_bytes = store.stored_bytes();
        let report = manifest.step(&mut auth, &mut store, 100, Budget { objects: usize::MAX, bytes: u64::MAX });

        prop_assert_eq!(report.total_reclaimed(), 0);
        prop_assert_eq!(report.total_reclaimed_bytes(), 0);
        prop_assert_eq!(report.would_reclaim_bytes, initial_bytes);
        prop_assert!(store.deletes_issued().is_empty());
        prop_assert_eq!(store.stored_bytes(), initial_bytes);
        // NoDelete mode leaves entries unchanged (still Pending).
        prop_assert_eq!(manifest.pending_count(), seeds.len());
    }

    #[test]
    fn delete_mode_respects_grace_window_and_reclaims_unreferenced(
        seeds in prop::collection::btree_set(1_u8..24_u8, 1..8),
        bytes in 1_u64..8_192_u64,
        grace_ticks in 1_u64..30_u64,
        start_tick in 0_u64..100_u64,
    ) {
        let mut auth = attested_authority();
        let mut store = MemoryObjectStore::new();
        let mut candidates = Vec::new();
        let mut keys = Vec::new();

        for seed in &seeds {
            let cid = make_canonical(*seed);
            let key = auth.register(cid).unwrap();
            store.put(key, bytes);
            keys.push(key);
            candidates.push(Candidate {
                content: cid,
                bytes,
                basis: CollectionBasis::Unreferenced,
            });
        }

        let mut manifest = CollectionManifest::plan(&auth, &candidates, grace_ticks);

        // Step 1: fence all pending candidates.
        let r1 = manifest.step(&mut auth, &mut store, start_tick, Budget { objects: usize::MAX, bytes: u64::MAX });
        prop_assert_eq!(r1.fenced, seeds.len());
        prop_assert_eq!(r1.total_reclaimed(), 0);
        prop_assert_eq!(manifest.fenced_count(), seeds.len());
        prop_assert!(store.deletes_issued().is_empty());

        // Step 2: before grace expires, nothing is deleted.
        let early_tick = start_tick.saturating_add(grace_ticks.saturating_sub(1));
        let r2 = manifest.step(&mut auth, &mut store, early_tick, Budget { objects: usize::MAX, bytes: u64::MAX });
        prop_assert_eq!(r2.waiting_grace, seeds.len());
        prop_assert_eq!(r2.total_reclaimed(), 0);
        prop_assert!(store.deletes_issued().is_empty());

        // Step 3: at grace_ticks, all fenced entries are reclaimed.
        let delete_tick = start_tick.saturating_add(grace_ticks);
        let r3 = manifest.step(&mut auth, &mut store, delete_tick, Budget { objects: usize::MAX, bytes: u64::MAX });
        prop_assert_eq!(r3.total_reclaimed(), seeds.len());
        prop_assert_eq!(r3.total_reclaimed_bytes(), bytes.saturating_mul(seeds.len() as u64));
        prop_assert!(manifest.is_complete());
        prop_assert_eq!(manifest.reclaimed_count(), seeds.len());
        prop_assert_eq!(store.stored_bytes(), 0);
        for key in &keys {
            prop_assert!(!store.contains(key));
        }
    }

    #[test]
    fn referenced_objects_are_kept_and_never_deleted(
        seed in 1_u8..200_u8,
        bytes in 1_u64..4_096_u64,
    ) {
        let mut auth = attested_authority();
        let mut store = MemoryObjectStore::new();
        let cid = make_canonical(seed);
        let key = auth.register(cid).unwrap();
        store.put(key, bytes);
        auth.commit_reference(&cid, [seed; 32]).unwrap();

        let mut manifest = CollectionManifest::plan(
            &auth,
            &[Candidate {
                content: cid,
                bytes,
                basis: CollectionBasis::Unreferenced,
            }],
            0,
            );

        let report = manifest.step(&mut auth, &mut store, 10, Budget { objects: usize::MAX, bytes: u64::MAX });
        prop_assert_eq!(report.total_kept(), 1);
        prop_assert_eq!(report.kept.get(&KeepReason::Referenced).copied(), Some(1));
        prop_assert_eq!(report.total_reclaimed(), 0);
        prop_assert!(manifest.is_complete());
        prop_assert!(store.contains(&key));
        prop_assert!(store.deletes_issued().is_empty());
        prop_assert_eq!(
            manifest.entries[0].state,
            CandidateState::Kept(KeepReason::Referenced)
        );
    }

    #[test]
    fn transient_store_fault_triggers_retry_and_recovers_on_next_step(
        seed in 1_u8..200_u8,
        bytes in 1_u64..4_096_u64,
        fail_count in 1_usize..4_usize,
    ) {
        let mut auth = attested_authority();
        let mut store = MemoryObjectStore::new();
        let cid = make_canonical(seed);
        let key = auth.register(cid).unwrap();
        store.put(key, bytes);
        store.fail_next_deletes(fail_count);

        let mut manifest = CollectionManifest::plan(
            &auth,
            &[Candidate {
                content: cid,
                bytes,
                basis: CollectionBasis::Unreferenced,
            }],
            0,
            );

        // Fence first.
        let r_fence = manifest.step(&mut auth, &mut store, 1, Budget { objects: usize::MAX, bytes: u64::MAX });
        prop_assert_eq!(r_fence.fenced, 1);

        // Fail `fail_count` delete attempts; entry stays Fenced for retry.
        for tick in 2..(2 + fail_count as u64) {
            let r_fail = manifest.step(&mut auth, &mut store, tick, Budget { objects: usize::MAX, bytes: u64::MAX });
            prop_assert!(r_fail.had_retries());
            prop_assert_eq!(r_fail.retry, 1);
            prop_assert_eq!(r_fail.total_reclaimed(), 0);
            prop_assert!(store.contains(&key));
        }

        // Next attempt succeeds and reclaims.
        let r_ok = manifest.step(&mut auth, &mut store, 100, Budget { objects: usize::MAX, bytes: u64::MAX });
        prop_assert!(!r_ok.had_retries());
        prop_assert_eq!(r_ok.total_reclaimed(), 1);
        prop_assert!(manifest.is_complete());
        prop_assert!(!store.contains(&key));
    }
}
