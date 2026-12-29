//! Property-based tests for `id_store::gc` (`CollectionManifest`, `Budget`,
//! `CollectorMode`, `MemoryObjectStore`, and `GenerationAuthority` safety).

use std::collections::BTreeMap;

use id_store::gc::{
    Budget, Candidate, CandidateState, CollectionBasis, CollectionManifest, CollectorMode,
    KeepReason, MANIFEST_SCHEMA, MemoryObjectStore,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};
use proptest::prelude::*;

fn cid(seed: u8) -> CanonicalId {
    CanonicalId {
        content_id: [seed; 32],
        payload_id: [seed.wrapping_add(1); 32],
    }
}

fn basis_from_bool(admin: bool) -> CollectionBasis {
    if admin {
        CollectionBasis::AdminOverride
    } else {
        CollectionBasis::Unreferenced
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `CollectionManifest::plan` must set `MANIFEST_SCHEMA`, deduplicate by
    /// `CanonicalId` keeping the larger byte count, sort descending by `bytes`
    /// then ascending by `CanonicalId`, and saturate `total_bytes`/`pending_bytes`.
    #[test]
    fn prop_plan_deduplicates_sorts_and_saturates(
        raw in proptest::collection::vec((0_u8..12, any::<u64>(), any::<bool>()), 0..=24),
        grace_ticks in 0_u64..100,
        enable_deletion in any::<bool>(),
    ) {
        let mut authority = GenerationAuthority::new();
        if enable_deletion {
            authority.attest_fence_proven();
            authority.attest_non_reuse_proven();
        }
        let mut expected_max: BTreeMap<CanonicalId, u64> = BTreeMap::new();
        let mut candidates = Vec::with_capacity(raw.len());
        for (id_byte, bytes, admin) in &raw {
            let canonical = cid(*id_byte);
            let _ = authority.register(canonical);
            expected_max
                .entry(canonical)
                .and_modify(|prev| {
                    if *bytes > *prev {
                        *prev = *bytes;
                    }
                })
                .or_insert(*bytes);
            candidates.push(Candidate {
                content: canonical,
                bytes: *bytes,
                basis: basis_from_bool(*admin),
            });
        }

        let manifest = CollectionManifest::plan(&authority, &candidates, grace_ticks);
        prop_assert_eq!(manifest.schema, MANIFEST_SCHEMA);
        prop_assert_eq!(manifest.grace_ticks, grace_ticks);
        prop_assert_eq!(
            manifest.mode,
            if enable_deletion {
                CollectorMode::Delete
            } else {
                CollectorMode::NoDelete
            }
        );
        prop_assert_eq!(manifest.entries.len(), expected_max.len());

        // Ordering: bytes descending, then CanonicalId ascending.
        for pair in manifest.entries.windows(2) {
            let a = &pair[0].candidate;
            let b = &pair[1].candidate;
            prop_assert!(
                a.bytes > b.bytes || (a.bytes == b.bytes && a.content < b.content)
            );
        }

        // Deduplicated byte sizes and saturating totals.
        let mut sat_total = 0_u64;
        for entry in &manifest.entries {
            let expected_bytes = expected_max.get(&entry.candidate.content).copied();
            prop_assert_eq!(expected_bytes, Some(entry.candidate.bytes));
            sat_total = sat_total.saturating_add(entry.candidate.bytes);
        }
        prop_assert_eq!(manifest.total_bytes(), sat_total);
        prop_assert_eq!(manifest.pending_bytes(), sat_total);
    }

    /// When deletion is unproven (`CollectorMode::NoDelete`), `step` must never
    /// mutate `MemoryObjectStore` or fence any generation in `GenerationAuthority`,
    /// while reporting `would_reclaim_bytes` for bounded pending sizes.
    #[test]
    fn prop_no_delete_mode_never_mutates_store_or_authority(
        specs in proptest::collection::vec((0_u8..16, 1_u64..=10_000_000, any::<bool>()), 1..=12),
        budget_objects in 1_usize..=8,
        budget_bytes in 1_u64..=5_000_000,
        now_tick in 0_u64..1000,
    ) {
        let mut authority = GenerationAuthority::new();
        let mut store = MemoryObjectStore::new();
        let mut candidates = Vec::new();
        for (id_byte, bytes, admin) in &specs {
            let canonical = cid(*id_byte);
            if let Ok(key) = authority.register(canonical) {
                store.put(key, *bytes);
            }
            candidates.push(Candidate {
                content: canonical,
                bytes: *bytes,
                basis: basis_from_bool(*admin),
            });
        }

        let auth_before = authority.clone();
        let store_before = store.clone();
        let mut manifest = CollectionManifest::plan(&authority, &candidates, 5);
        prop_assert_eq!(manifest.mode, CollectorMode::NoDelete);

        let expected_pending_bytes = manifest.pending_bytes();
        let report = manifest.step(
            &mut authority,
            &mut store,
            now_tick,
            Budget {
                objects: budget_objects,
                bytes: budget_bytes,
            },
        );

        prop_assert_eq!(authority, auth_before);
        prop_assert_eq!(&store, &store_before);
        prop_assert!(store.deletes_issued().is_empty());
        prop_assert_eq!(report.total_reclaimed(), 0);
        prop_assert_eq!(report.total_reclaimed_bytes(), 0);
        prop_assert_eq!(report.would_reclaim_bytes, expected_pending_bytes);
    }

    /// In `CollectorMode::Delete`, referenced objects must always be kept
    /// (`KeepReason::Referenced`) and never deleted from `MemoryObjectStore`,
    /// while unreferenced objects progress deterministically through fencing,
    /// grace elapsed, retry on `StoreFault::Unavailable`, and final reclamation.
    #[test]
    fn prop_delete_mode_preserves_referenced_and_retries_faults(
        items in proptest::collection::vec((0_u8..20, 1_u64..=50_000, any::<bool>()), 1..=10),
        grace_ticks in 0_u64..=10,
        fault_count in 0_usize..=3,
        budget_objects in 1_usize..=4,
    ) {
        let mut authority = GenerationAuthority::new();
        authority.attest_fence_proven();
        authority.attest_non_reuse_proven();

        let mut store = MemoryObjectStore::new();
        let mut candidates = Vec::new();
        let mut referenced_keys = Vec::new();
        let mut unreferenced_keys = Vec::new();

        for (idx, (id_byte, bytes, is_ref)) in items.iter().enumerate() {
            let canonical = cid(*id_byte);
            if let Ok(key) = authority.register(canonical) {
                store.put(key, *bytes);
                if *is_ref {
                    let ref_id = [(idx as u8).wrapping_add(1); 32];
                    let Ok(()) = authority.commit_reference(&canonical, ref_id) else {
                        return Err(TestCaseError::fail("commit_reference failed"));
                    };
                    referenced_keys.push(key);
                } else {
                    unreferenced_keys.push(key);
                }
                candidates.push(Candidate {
                    content: canonical,
                    bytes: *bytes,
                    basis: CollectionBasis::Unreferenced,
                });
            }
        }

        store.fail_next_deletes(fault_count);
        let mut manifest = CollectionManifest::plan(&authority, &candidates, grace_ticks);
        let mut tick = 10_u64;

        // Drive bounded steps until complete (generous cap well above worst case).
        for _ in 0..64 {
            if manifest.is_complete() {
                break;
            }
            let _ = manifest.step(
                &mut authority,
                &mut store,
                tick,
                Budget {
                    objects: budget_objects,
                    bytes: 1_000_000,
                },
            );
            tick = tick.saturating_add(grace_ticks.saturating_add(1));
        }

        prop_assert!(manifest.is_complete());
        prop_assert_eq!(manifest.pending_count(), 0);
        prop_assert_eq!(manifest.fenced_count(), 0);
        prop_assert_eq!(manifest.kept_count(), referenced_keys.len());
        prop_assert_eq!(manifest.reclaimed_count(), unreferenced_keys.len());

        for key in &referenced_keys {
            prop_assert!(store.contains(key));
        }
        for key in &unreferenced_keys {
            prop_assert!(!store.contains(key));
        }
        for entry in &manifest.entries {
            if referenced_keys.iter().any(|k| k.content_id == entry.candidate.content.content_id) {
                prop_assert_eq!(entry.state, CandidateState::Kept(KeepReason::Referenced));
            }
        }
    }
}
