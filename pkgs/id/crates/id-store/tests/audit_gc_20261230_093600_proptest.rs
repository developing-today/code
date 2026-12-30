#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Additive audit property-based test suite for `id_store::gc`
//! (slice C9137-02; Refs #10170, #10156, #9137, #20411, #5884, #4405).
//!
//! Validates invariants across `CollectionManifest`, `Budget`, `StepReport`,
//! and `MemoryObjectStore`:
//! - Duplicate candidate collapsing (retaining larger size), deterministic
//!   descending-byte / ascending-`CanonicalId` ordering, and `Unknown` keeping
//! - `CollectorMode::NoDelete` safety when either authority proof is absent
//! - Full resumable `Pending -> Fenced -> Grace -> Reclaimed` lifecycle with
//!   `CollectionBasis` accounting (`Unreferenced` vs `AdminOverride`)
//! - Late-arriving reference, intent, and lease protection between plan and fence
//! - Retryable `MemoryObjectStore` delete faults and manifest-clone resumption
//! - First-delete byte-budget exception so large objects always progress

use id_store::gc::{
    Budget, Candidate, CandidateState, CollectionBasis, CollectionManifest, CollectorMode,
    KeepReason, MANIFEST_SCHEMA, MemoryObjectStore,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};
use proptest::prelude::*;

fn canonical_from_tag(tag: u8) -> CanonicalId {
    let mut content_id = [0u8; 32];
    let mut payload_id = [0u8; 32];
    content_id[0] = tag;
    content_id[31] = tag.wrapping_mul(17).wrapping_add(3);
    payload_id[0] = tag.wrapping_add(100);
    payload_id[31] = tag.wrapping_mul(31).wrapping_add(7);
    CanonicalId {
        content_id,
        payload_id,
    }
}

fn arb_basis() -> impl Strategy<Value = CollectionBasis> {
    prop_oneof![
        Just(CollectionBasis::Unreferenced),
        Just(CollectionBasis::AdminOverride),
    ]
}

fn proven_authority() -> GenerationAuthority {
    let mut auth = GenerationAuthority::new();
    auth.attest_fence_proven();
    auth.attest_non_reuse_proven();
    auth
}

proptest! {
    #[test]
    fn prop_plan_dedups_retaining_larger_size_sorts_and_marks_unknown(
        live_specs in prop::collection::vec((1u8..=40u8, 1u64..100_000u64, arb_basis()), 1..=8),
        unknown_tag in 100u8..=150u8,
        unknown_bytes in 1u64..50_000u64,
        grace_ticks in 0u64..100u64,
    ) {
        let mut auth = proven_authority();
        let mut candidates = Vec::new();
        for &(tag, bytes, basis) in &live_specs {
            let cid = canonical_from_tag(tag);
            let _ = auth.register(cid);
            candidates.push(Candidate {
                content: cid,
                bytes,
                basis,
            });
            // Propose a duplicate with smaller or equal bytes to verify larger-size retention.
            candidates.push(Candidate {
                content: cid,
                bytes: bytes / 2,
                basis,
            });
        }
        let unknown_cid = canonical_from_tag(unknown_tag);
        candidates.push(Candidate {
            content: unknown_cid,
            bytes: unknown_bytes,
            basis: CollectionBasis::Unreferenced,
        });

        let manifest = CollectionManifest::plan(&auth, &candidates, grace_ticks);
        prop_assert_eq!(manifest.schema, MANIFEST_SCHEMA);
        prop_assert_eq!(manifest.mode, CollectorMode::Delete);
        prop_assert_eq!(manifest.grace_ticks, grace_ticks);
        prop_assert_eq!(
            manifest.pending_count() + manifest.kept_count(),
            manifest.entries.len()
        );

        // Entries must be sorted by bytes descending, then CanonicalId ascending.
        for pair in manifest.entries.windows(2) {
            let a = pair[0].candidate;
            let b = pair[1].candidate;
            prop_assert!(
                a.bytes > b.bytes || (a.bytes == b.bytes && a.content < b.content),
                "manifest ordering violated: {a:?} before {b:?}"
            );
        }

        // Unknown candidate must be kept with KeepReason::Unknown.
        let unknown_entry = manifest
            .entries
            .iter()
            .find(|e| e.candidate.content == unknown_cid)
            .unwrap();
        prop_assert_eq!(unknown_entry.state, CandidateState::Kept(KeepReason::Unknown));
    }

    #[test]
    fn prop_no_delete_mode_never_mutates_or_deletes(
        specs in prop::collection::vec((1u8..=30u8, 1u64..10_000u64, arb_basis()), 1..=6),
        prove_fence_only in any::<bool>(),
        now_tick in 0u64..10_000u64,
    ) {
        let mut auth = GenerationAuthority::new();
        if prove_fence_only {
            auth.attest_fence_proven();
        } else {
            auth.attest_non_reuse_proven();
        }
        let mut store = MemoryObjectStore::new();
        let mut candidates = Vec::new();
        for (tag, bytes, basis) in specs {
            let cid = canonical_from_tag(tag);
            if let Ok(key) = auth.register(cid) {
                store.put(key, bytes);
                candidates.push(Candidate {
                    content: cid,
                    bytes,
                    basis,
                });
            }
        }
        let initial_stored = store.stored_bytes();
        let mut manifest = CollectionManifest::plan(&auth, &candidates, 5);
        prop_assert_eq!(manifest.mode, CollectorMode::NoDelete);
        prop_assert!(!manifest.mode.allows_delete());

        let expected_pending_bytes = manifest.pending_bytes();
        let report = manifest.step(
            &mut auth,
            &mut store,
            now_tick,
            Budget {
                objects: 100,
                bytes: u64::MAX,
            },
        );
        prop_assert_eq!(report.fenced, 0);
        prop_assert_eq!(report.total_reclaimed(), 0);
        prop_assert_eq!(report.would_reclaim_bytes, expected_pending_bytes);
        prop_assert_eq!(store.stored_bytes(), initial_stored);
        prop_assert!(store.deletes_issued().is_empty());
        prop_assert_eq!(manifest.fenced_count(), 0);
    }

    #[test]
    fn prop_delete_lifecycle_respects_grace_and_basis_accounting(
        specs in prop::collection::vec((1u8..=25u8, 1u64..20_000u64, arb_basis()), 1..=6),
        grace_ticks in 1u64..50u64,
        start_tick in 0u64..10_000u64,
    ) {
        let mut auth = proven_authority();
        let mut store = MemoryObjectStore::new();
        let mut candidates = Vec::new();
        let mut keys = Vec::new();
        for (tag, bytes, basis) in specs {
            let cid = canonical_from_tag(tag);
            if let Ok(key) = auth.register(cid) {
                store.put(key, bytes);
                keys.push(key);
                candidates.push(Candidate {
                    content: cid,
                    bytes,
                    basis,
                });
            }
        }
        prop_assume!(!candidates.is_empty());

        let mut manifest = CollectionManifest::plan(&auth, &candidates, grace_ticks);
        let expected_total_bytes = manifest.total_bytes();
        let expected_count = manifest.entries.len();

        // Step 1: Fence all pending candidates at start_tick.
        let fence_report = manifest.step(
            &mut auth,
            &mut store,
            start_tick,
            Budget {
                objects: expected_count + 1,
                bytes: u64::MAX,
            },
        );
        prop_assert_eq!(fence_report.fenced, expected_count);
        prop_assert_eq!(fence_report.total_reclaimed(), 0);
        prop_assert_eq!(manifest.fenced_count(), expected_count);

        // Step 2: Before grace expires, all fenced candidates must wait.
        let wait_report = manifest.step(
            &mut auth,
            &mut store,
            start_tick.saturating_add(grace_ticks - 1),
            Budget {
                objects: expected_count + 1,
                bytes: u64::MAX,
            },
        );
        prop_assert_eq!(wait_report.waiting_grace, expected_count);
        prop_assert_eq!(wait_report.total_reclaimed(), 0);
        prop_assert!(store.deletes_issued().is_empty());

        // Step 3: At exact grace expiry, all candidates are reclaimed.
        let del_report = manifest.step(
            &mut auth,
            &mut store,
            start_tick.saturating_add(grace_ticks),
            Budget {
                objects: expected_count + 1,
                bytes: u64::MAX,
            },
        );
        prop_assert_eq!(del_report.total_reclaimed(), expected_count);
        prop_assert_eq!(del_report.total_reclaimed_bytes(), expected_total_bytes);
        prop_assert!(manifest.is_complete());
        prop_assert_eq!(manifest.reclaimed_count(), expected_count);
        prop_assert_eq!(store.stored_bytes(), 0);
        for key in &keys {
            prop_assert!(!store.contains(key));
        }
    }

    #[test]
    fn prop_late_reference_intent_and_lease_keep_candidates(
        bytes in 1u64..50_000u64,
        now_tick in 10u64..10_000u64,
    ) {
        let mut auth = proven_authority();
        let mut store = MemoryObjectStore::new();

        let cid_ref = canonical_from_tag(1);
        let cid_intent = canonical_from_tag(2);
        let cid_lease = canonical_from_tag(3);

        let key_ref = auth.register(cid_ref).unwrap();
        let key_intent = auth.register(cid_intent).unwrap();
        let key_lease = auth.register(cid_lease).unwrap();
        store.put(key_ref, bytes);
        store.put(key_intent, bytes);
        store.put(key_lease, bytes);

        let candidates = vec![
            Candidate {
                content: cid_ref,
                bytes,
                basis: CollectionBasis::Unreferenced,
            },
            Candidate {
                content: cid_intent,
                bytes,
                basis: CollectionBasis::Unreferenced,
            },
            Candidate {
                content: cid_lease,
                bytes,
                basis: CollectionBasis::AdminOverride,
            },
        ];

        let mut manifest = CollectionManifest::plan(&auth, &candidates, 0);

        // Mutate authority after planning but before fencing.
        auth.commit_reference(&cid_ref, [1u8; 32]).unwrap();
        auth.open_intent(&cid_intent, [2u8; 32]).unwrap();
        auth.acquire_lease(&cid_lease, [3u8; 32], now_tick.saturating_add(50))
            .unwrap();

        let report = manifest.step(
            &mut auth,
            &mut store,
            now_tick,
            Budget {
                objects: 10,
                bytes: u64::MAX,
            },
        );
        prop_assert_eq!(report.fenced, 0);
        prop_assert_eq!(report.total_kept(), 3);
        prop_assert_eq!(report.kept.get(&KeepReason::Referenced).copied(), Some(1));
        prop_assert_eq!(report.kept.get(&KeepReason::IntentPending).copied(), Some(1));
        prop_assert_eq!(report.kept.get(&KeepReason::Leased).copied(), Some(1));
        prop_assert!(manifest.is_complete());
        prop_assert_eq!(manifest.kept_count(), 3);
        prop_assert!(store.deletes_issued().is_empty());
    }

    #[test]
    fn prop_store_fault_retries_and_cloned_manifest_resumes_cleanly(
        bytes in 1u64..100_000u64,
        fail_count in 1usize..=3usize,
        budget_bytes in 0u64..500u64,
    ) {
        let mut auth = proven_authority();
        let mut store = MemoryObjectStore::new();
        let cid = canonical_from_tag(77);
        let key = auth.register(cid).unwrap();
        store.put(key, bytes);

        let mut manifest = CollectionManifest::plan(
            &auth,
            &[Candidate {
                content: cid,
                bytes,
                basis: CollectionBasis::Unreferenced,
            }],
            0,
        );

        // Fence candidate.
        let r1 = manifest.step(
            &mut auth,
            &mut store,
            10,
            Budget {
                objects: 1,
                bytes: budget_bytes,
            },
        );
        prop_assert_eq!(r1.fenced, 1);

        // Inject fail_count transient delete faults; each step must report retry without completing.
        store.fail_next_deletes(fail_count);
        for _ in 0..fail_count {
            let rf = manifest.step(
                &mut auth,
                &mut store,
                10,
                Budget {
                    objects: 1,
                    bytes: budget_bytes,
                },
            );
            prop_assert!(rf.had_retries());
            prop_assert_eq!(rf.total_reclaimed(), 0);
            prop_assert!(!manifest.is_complete());
        }

        // Resume from a saved/cloned copy of the manifest; first-delete exception allows
        // reclamation even when bytes > budget_bytes.
        let mut resumed = manifest.clone();
        let r_done = resumed.step(
            &mut auth,
            &mut store,
            10,
            Budget {
                objects: 1,
                bytes: budget_bytes,
            },
        );
        prop_assert!(!r_done.had_retries());
        prop_assert_eq!(r_done.total_reclaimed(), 1);
        prop_assert_eq!(r_done.total_reclaimed_bytes(), bytes);
        prop_assert!(resumed.is_complete());
        prop_assert!(!store.contains(&key));
    }
}
