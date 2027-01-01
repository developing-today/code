//! Pass-5 property-based audit tests for `id_store::gc`.
//!
//! Covers `CollectionManifest::plan` deduplication and descending-size ordering,
//! `CollectorMode::NoDelete` non-mutation guarantees, `CollectorMode::Delete`
//! fence/grace/delete progression with `Budget` limits and `MemoryObjectStore`
//! fault recovery, and reference/lease keep-reason protection.

use id_store::gc::{
    Budget, Candidate, CandidateState, CollectionBasis, CollectionManifest, CollectorMode,
    KeepReason, MANIFEST_SCHEMA, MemoryObjectStore,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};
use proptest::prelude::*;
use std::collections::BTreeMap;

fn canonical_from_tag(tag: u8) -> CanonicalId {
    CanonicalId {
        content_id: [tag; 32],
        payload_id: [tag.wrapping_add(1); 32],
    }
}

fn basis_strategy() -> impl Strategy<Value = CollectionBasis> {
    prop_oneof![
        Just(CollectionBasis::Unreferenced),
        Just(CollectionBasis::AdminOverride),
    ]
}

proptest! {
    #[test]
    fn plan_deduplicates_keeps_largest_size_and_orders_descending(
        raw in prop::collection::vec((1u8..16u8, 1u64..100_000u64, basis_strategy()), 1..20),
        enable_delete in any::<bool>(),
        grace_ticks in 0u64..50u64,
    ) {
        let mut authority = GenerationAuthority::new();
        if enable_delete {
            authority.attest_fence_proven();
            authority.attest_non_reuse_proven();
        }

        // Register even tags; leave odd tags unknown.
        let mut expected_max: BTreeMap<CanonicalId, u64> = BTreeMap::new();
        let mut candidates = Vec::with_capacity(raw.len());
        for (tag, bytes, basis) in raw {
            let cid = canonical_from_tag(tag);
            if tag % 2 == 0 {
                let _ = authority.register(cid);
            }
            expected_max
                .entry(cid)
                .and_modify(|prev| {
                    if bytes > *prev {
                        *prev = bytes;
                    }
                })
                .or_insert(bytes);
            candidates.push(Candidate {
                content: cid,
                bytes,
                basis,
            });
        }

        let manifest = CollectionManifest::plan(&authority, &candidates, grace_ticks);
        prop_assert_eq!(manifest.schema, MANIFEST_SCHEMA);
        prop_assert_eq!(manifest.grace_ticks, grace_ticks);
        prop_assert_eq!(
            manifest.mode,
            if enable_delete {
                CollectorMode::Delete
            } else {
                CollectorMode::NoDelete
            }
        );
        prop_assert_eq!(manifest.entries.len(), expected_max.len());

        // Entries must be sorted by bytes descending, then content ascending.
        for pair in manifest.entries.windows(2) {
            let a = &pair[0];
            let b = &pair[1];
            let ordered = a.candidate.bytes > b.candidate.bytes
                || (a.candidate.bytes == b.candidate.bytes
                    && a.candidate.content < b.candidate.content);
            prop_assert!(ordered, "manifest entries out of canonical order");
        }

        for entry in &manifest.entries {
            prop_assert_eq!(expected_max.get(&entry.candidate.content), Some(&entry.candidate.bytes));
            if entry.candidate.content.content_id[0] % 2 == 0 {
                prop_assert_eq!(entry.state, CandidateState::Pending);
            } else {
                prop_assert_eq!(entry.state, CandidateState::Kept(KeepReason::Unknown));
            }
        }
    }

    #[test]
    fn no_delete_mode_reports_would_reclaim_without_mutating_state(
        tags in prop::collection::btree_set(1u8..32u8, 1..10),
        bytes_per_obj in 1u64..10_000u64,
        now_tick in 0u64..1_000u64,
    ) {
        let mut authority = GenerationAuthority::new();
        let mut store = MemoryObjectStore::new();
        let mut candidates = Vec::new();
        for tag in tags {
            let cid = canonical_from_tag(tag);
            if let Ok(key) = authority.register(cid) {
                store.put(key, bytes_per_obj);
                candidates.push(Candidate {
                    content: cid,
                    bytes: bytes_per_obj,
                    basis: CollectionBasis::Unreferenced,
                });
            }
        }

        let mut manifest = CollectionManifest::plan(&authority, &candidates, 5);
        prop_assert_eq!(manifest.mode, CollectorMode::NoDelete);
        let expected_pending = manifest.pending_bytes();

        let report = manifest.step(
            &mut authority,
            &mut store,
            now_tick,
            Budget {
                objects: 100,
                bytes: u64::MAX,
            },
        );
        prop_assert_eq!(report.would_reclaim_bytes, expected_pending);
        prop_assert_eq!(report.fenced, 0);
        prop_assert_eq!(report.total_reclaimed(), 0);
        prop_assert!(store.deletes_issued().is_empty());
        prop_assert_eq!(manifest.pending_count(), candidates.len());
    }

    #[test]
    fn delete_lifecycle_respects_grace_budget_and_resumes_after_store_faults(
        tags in prop::collection::btree_set(1u8..20u8, 1..6),
        grace_ticks in 1u64..20u64,
        fault_count in 0usize..3usize,
        obj_budget in 1usize..4usize,
    ) {
        let mut authority = GenerationAuthority::new();
        authority.attest_fence_proven();
        authority.attest_non_reuse_proven();

        let mut store = MemoryObjectStore::new();
        let mut candidates = Vec::new();
        let mut keys = Vec::new();
        for (idx, tag) in tags.into_iter().enumerate() {
            let cid = canonical_from_tag(tag);
            let bytes = 1_024u64.saturating_mul(u64::try_from(idx + 1).unwrap_or(1));
            if let Ok(key) = authority.register(cid) {
                store.put(key, bytes);
                keys.push(key);
                let basis = if idx % 2 == 0 {
                    CollectionBasis::Unreferenced
                } else {
                    CollectionBasis::AdminOverride
                };
                candidates.push(Candidate {
                    content: cid,
                    bytes,
                    basis,
                });
            }
        }

        let mut manifest = CollectionManifest::plan(&authority, &candidates, grace_ticks);
        let budget = Budget {
            objects: obj_budget,
            bytes: u64::MAX,
        };

        // Fence all candidates at tick 100.
        for _ in 0..=candidates.len() {
            if manifest.pending_count() == 0 {
                break;
            }
            let _ = manifest.step(&mut authority, &mut store, 100, budget);
        }
        prop_assert_eq!(manifest.pending_count(), 0);
        prop_assert_eq!(manifest.fenced_count(), candidates.len());

        // Before grace elapses, zero deletes occur and waiting_grace > 0.
        let early = manifest.step(
            &mut authority,
            &mut store,
            100u64.saturating_add(grace_ticks.saturating_sub(1)),
            budget,
        );
        prop_assert!(early.waiting_grace > 0);
        prop_assert_eq!(early.total_reclaimed(), 0);
        prop_assert!(store.deletes_issued().is_empty());

        // Inject transient store faults, then step after grace until complete.
        store.fail_next_deletes(fault_count);
        let after_grace = 100u64.saturating_add(grace_ticks);
        let mut saw_retry = false;
        for _ in 0..(candidates.len() + fault_count + 4) {
            if manifest.is_complete() {
                break;
            }
            let rep = manifest.step(&mut authority, &mut store, after_grace, budget);
            if rep.had_retries() {
                saw_retry = true;
            }
        }

        if fault_count > 0 {
            prop_assert!(saw_retry, "expected at least one retry when faults injected");
        }
        prop_assert!(manifest.is_complete());
        prop_assert_eq!(manifest.reclaimed_count(), candidates.len());
        prop_assert_eq!(manifest.kept_count(), 0);
        for key in keys {
            prop_assert!(!store.contains(&key));
        }
    }

    #[test]
    fn referenced_or_leased_candidate_is_kept_and_not_deleted(
        tag in 1u8..64u8,
        use_lease in any::<bool>(),
    ) {
        let mut authority = GenerationAuthority::new();
        authority.attest_fence_proven();
        authority.attest_non_reuse_proven();

        let cid = canonical_from_tag(tag);
        let Ok(key) = authority.register(cid) else {
            return Ok(());
        };
        let mut store = MemoryObjectStore::new();
        store.put(key, 4_096);

        let candidate = Candidate {
            content: cid,
            bytes: 4_096,
            basis: CollectionBasis::Unreferenced,
        };
        let mut manifest = CollectionManifest::plan(&authority, &[candidate], 0);

        if use_lease {
            let _ = authority.acquire_lease(&cid, [tag; 32], 500);
        } else {
            let _ = authority.commit_reference(&cid, [tag; 32]);
        }

        let report = manifest.step(
            &mut authority,
            &mut store,
            10,
            Budget {
                objects: 10,
                bytes: u64::MAX,
            },
        );
        prop_assert!(manifest.is_complete());
        prop_assert_eq!(manifest.kept_count(), 1);
        prop_assert_eq!(manifest.reclaimed_count(), 0);
        prop_assert_eq!(report.total_kept(), 1);
        prop_assert!(store.contains(&key));
    }
}
