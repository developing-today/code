//! Property-based audit tests for `id_store::gc` (run 163600).
//!
//! Audits `pkgs/id/crates/id-store/src/gc.rs` (Rank #4, seed `14b5c54063`):
//! - Plan ordering (descending by bytes), schema tag, and mode selection from authority proofs
//! - `CollectorMode::NoDelete` safety: zero fences, zero physical deletes, accurate dry-run counts
//! - `CollectorMode::Delete` grace enforcement, chunked budget convergence, and partition invariants
//! - Separation of `CollectionBasis::Unreferenced` and `CollectionBasis::AdminOverride` tallies
//!
//! Refs #4405, #20785, #10170, #10156

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::gc::{
    Budget, Candidate, CandidateState, CollectionBasis, CollectionManifest, CollectorMode,
    MANIFEST_SCHEMA, MemoryObjectStore,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};
use proptest::prelude::*;

const WIDE_BUDGET: Budget = Budget {
    objects: usize::MAX,
    bytes: u64::MAX,
};

fn canonical_id(index: u8) -> CanonicalId {
    let mut content_id = [0u8; 32];
    content_id[0] = index;
    let mut payload_id = [0u8; 32];
    payload_id[0] = index.wrapping_add(128);
    CanonicalId {
        content_id,
        payload_id,
    }
}

fn basis_strategy() -> impl Strategy<Value = CollectionBasis> {
    prop_oneof![
        Just(CollectionBasis::Unreferenced),
        Just(CollectionBasis::AdminOverride),
    ]
}

fn setup_world(
    authority: &mut GenerationAuthority,
    specs: &[(u64, CollectionBasis)],
) -> (MemoryObjectStore, Vec<Candidate>) {
    let mut store = MemoryObjectStore::new();
    let mut candidates = Vec::with_capacity(specs.len());
    for (idx, (bytes, basis)) in specs.iter().enumerate() {
        let id = canonical_id(u8::try_from(idx).unwrap());
        let key = authority.register(id).unwrap();
        store.put(key, *bytes);
        candidates.push(Candidate {
            content: id,
            bytes: *bytes,
            basis: *basis,
        });
    }
    (store, candidates)
}

proptest! {
    #[test]
    fn plan_sorts_largest_first_and_selects_mode_from_authority_proofs(
        specs in prop::collection::vec((0u64..1_000_000u64, basis_strategy()), 0..16),
        fence_proven in any::<bool>(),
        non_reuse_proven in any::<bool>(),
        grace_ticks in 0u64..500u64,
    ) {
        let mut authority = GenerationAuthority::new();
        if fence_proven {
            authority.attest_fence_proven();
        }
        if non_reuse_proven {
            authority.attest_non_reuse_proven();
        }
        let (_store, candidates) = setup_world(&mut authority, &specs);
        let manifest = CollectionManifest::plan(&authority, &candidates, grace_ticks);

        prop_assert_eq!(manifest.schema, MANIFEST_SCHEMA);
        prop_assert_eq!(manifest.grace_ticks, grace_ticks);
        let expected_mode = if fence_proven && non_reuse_proven {
            CollectorMode::Delete
        } else {
            CollectorMode::NoDelete
        };
        prop_assert_eq!(manifest.mode, expected_mode);
        prop_assert_eq!(manifest.entries.len(), candidates.len());

        for window in manifest.entries.windows(2) {
            prop_assert!(window[0].candidate.bytes >= window[1].candidate.bytes);
        }

        let expected_total: u64 = specs
            .iter()
            .fold(0u64, |acc, (b, _)| acc.saturating_add(*b));
        prop_assert_eq!(manifest.total_bytes(), expected_total);
        prop_assert_eq!(manifest.pending_bytes(), expected_total);
        prop_assert_eq!(manifest.pending_count(), candidates.len());
    }

    #[test]
    fn no_delete_mode_never_fences_or_deletes_and_reports_dry_run_totals(
        specs in prop::collection::vec((0u64..1_000_000u64, basis_strategy()), 1..16),
        prove_fence_only in any::<bool>(),
        grace_ticks in 0u64..200u64,
    ) {
        let mut authority = GenerationAuthority::new();
        if prove_fence_only {
            authority.attest_fence_proven();
        } else {
            authority.attest_non_reuse_proven();
        }
        let (mut store, candidates) = setup_world(&mut authority, &specs);
        let initial_bytes = store.stored_bytes();
        let mut manifest = CollectionManifest::plan(&authority, &candidates, grace_ticks);
        prop_assert_eq!(manifest.mode, CollectorMode::NoDelete);

        let report = manifest.step(&mut authority, &mut store, grace_ticks, WIDE_BUDGET);
        prop_assert_eq!(report.fenced, 0);
        prop_assert_eq!(report.total_reclaimed(), 0);
        prop_assert_eq!(report.total_reclaimed_bytes(), 0);
        prop_assert_eq!(manifest.pending_count(), candidates.len());
        prop_assert_eq!(report.would_reclaim_bytes, initial_bytes);
        prop_assert!(store.deletes_issued().is_empty());
        prop_assert_eq!(store.stored_bytes(), initial_bytes);
        prop_assert!(manifest.entries.iter().all(|e| e.state == CandidateState::Pending));
    }

    #[test]
    fn delete_mode_respects_grace_and_converges_under_chunked_budgets(
        specs in prop::collection::vec((1u64..50_000u64, basis_strategy()), 1..16),
        grace_ticks in 1u64..100u64,
        obj_budget in 1usize..=4usize,
    ) {
        let mut authority = GenerationAuthority::new();
        authority.attest_fence_proven();
        authority.attest_non_reuse_proven();
        let (mut store, candidates) = setup_world(&mut authority, &specs);
        let mut manifest = CollectionManifest::plan(&authority, &candidates, grace_ticks);
        prop_assert_eq!(manifest.mode, CollectorMode::Delete);

        let chunk = Budget {
            objects: obj_budget,
            bytes: u64::MAX,
        };

        // Fence all entries at t = 0; no physical delete may occur before grace elapses.
        let mut guard = 0usize;
        while manifest.pending_count() > 0 {
            let report = manifest.step(&mut authority, &mut store, 0, chunk);
            prop_assert_eq!(report.total_reclaimed(), 0);
            prop_assert!(store.deletes_issued().is_empty());
            prop_assert_eq!(
                manifest.pending_count()
                    + manifest.fenced_count()
                    + manifest.reclaimed_count()
                    + manifest.kept_count(),
                manifest.entries.len()
            );
            guard += 1;
            prop_assert!(guard <= specs.len() + 2);
        }
        prop_assert_eq!(manifest.fenced_count(), specs.len());

        // Stepping strictly before grace completes must still delete nothing.
        let pre_grace = manifest.step(&mut authority, &mut store, grace_ticks - 1, WIDE_BUDGET);
        prop_assert_eq!(pre_grace.total_reclaimed(), 0);
        prop_assert!(store.deletes_issued().is_empty());

        // At t = grace_ticks, chunked steps converge to complete reclamation.
        let mut total_unreferenced = 0usize;
        let mut total_admin = 0usize;
        let mut total_bytes_reclaimed = 0u64;
        let mut del_guard = 0usize;
        while !manifest.is_complete() {
            let report = manifest.step(&mut authority, &mut store, grace_ticks, chunk);
            total_unreferenced += report
                .reclaimed
                .get(&CollectionBasis::Unreferenced)
                .copied()
                .unwrap_or(0);
            total_admin += report
                .reclaimed
                .get(&CollectionBasis::AdminOverride)
                .copied()
                .unwrap_or(0);
            total_bytes_reclaimed += report.total_reclaimed_bytes();
            prop_assert_eq!(
                manifest.pending_count()
                    + manifest.fenced_count()
                    + manifest.reclaimed_count()
                    + manifest.kept_count(),
                manifest.entries.len()
            );
            del_guard += 1;
            prop_assert!(del_guard <= specs.len() + 2);
        }

        let expected_unreferenced = specs
            .iter()
            .filter(|(_, b)| *b == CollectionBasis::Unreferenced)
            .count();
        let expected_admin = specs
            .iter()
            .filter(|(_, b)| *b == CollectionBasis::AdminOverride)
            .count();
        let expected_bytes: u64 = specs.iter().map(|(b, _)| *b).sum();

        prop_assert_eq!(total_unreferenced, expected_unreferenced);
        prop_assert_eq!(total_admin, expected_admin);
        prop_assert_eq!(total_bytes_reclaimed, expected_bytes);
        prop_assert_eq!(manifest.reclaimed_count(), specs.len());
        prop_assert_eq!(store.stored_bytes(), 0);
        prop_assert_eq!(store.deletes_issued().len(), specs.len());
    }
}
