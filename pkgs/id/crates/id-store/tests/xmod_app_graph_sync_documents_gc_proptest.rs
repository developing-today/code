//! Cross-module property-based integration tests spanning `app_graph_sync`,
//! `documents`, and `gc`.
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_store::app_graph_sync::{
    AppGraphSyncError, CONFLICT_PREDICATE, FlagshipApp, MAX_LINE_BYTES, ParsedTriple,
    ReplicaSnapshot, app_graph_id, parse_app_graph_records, reconcile_app_snapshots,
};
use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use id_store::gc::{
    Budget, Candidate, CandidateState, CollectionBasis, CollectionManifest, CollectorMode,
    KeepReason, MANIFEST_SCHEMA, MemoryObjectStore,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};
use proptest::prelude::*;

fn proven_authority() -> GenerationAuthority {
    let mut auth = GenerationAuthority::new();
    auth.attest_fence_proven();
    auth.attest_non_reuse_proven();
    auth
}

fn canonical_from_doc(doc: &DocumentRef, salt: u8) -> CanonicalId {
    let content_id = *doc.content.as_bytes();
    let mut payload_id = content_id;
    payload_id[0] ^= salt.wrapping_add(1);
    CanonicalId {
        content_id,
        payload_id,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `parse_app_graph_records` enforces app prefixes and empty-export forms,
    /// `app_graph_id` is deterministic and namespace-scoped, and
    /// `reconcile_app_snapshots` is commutative while surfacing scalar conflicts.
    #[test]
    fn prop_app_graph_parse_and_reconcile_commutativity_and_conflicts(
        app_idx in 0usize..4,
        ns_a in "[a-z0-9_-]{1,16}",
        ns_b in "[a-z0-9_-]{1,16}",
        item_id in "[a-z0-9]{1,12}",
        val_a in "[a-z0-9]{1,12}",
        val_b in "[a-z0-9]{1,12}",
        clock_a in 1u64..10_000,
        clock_b in 1u64..10_000,
    ) {
        let app = FlagshipApp::ALL[app_idx];
        let other_app = FlagshipApp::ALL[(app_idx + 1) % 4];

        // app_graph_id determinism & separation.
        prop_assert_eq!(app_graph_id(app, &ns_a), app_graph_id(app, &ns_a));
        prop_assert_ne!(app_graph_id(app, &ns_a), app_graph_id(other_app, &ns_a));
        if ns_a != ns_b {
            prop_assert_ne!(app_graph_id(app, &ns_a), app_graph_id(app, &ns_b));
        }

        // Empty exports parse cleanly.
        prop_assert!(
            parse_app_graph_records(app, "")
                .map_err(|e| TestCaseError::fail(e.to_string()))?
                .is_empty()
        );
        prop_assert!(
            parse_app_graph_records(app, "GRAPH_EXPORT empty")
                .map_err(|e| TestCaseError::fail(e.to_string()))?
                .is_empty()
        );

        let subj = format!("{}{item_id}", app.prefix());
        let line_a = format!("{subj}\ttitle\t\"{val_a}\"");
        let line_b = format!("{subj}\ttitle\t\"{val_b}\"");

        // Cross-app prefix must fail closed.
        let wrong_line = format!("{}{item_id}\ttitle\t\"{val_a}\"", other_app.prefix());
        prop_assert!(parse_app_graph_records(app, &wrong_line).is_err());

        let triples_a = parse_app_graph_records(app, &line_a)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let triples_b = parse_app_graph_records(app, &line_b)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(triples_a.len(), 1);
        prop_assert_eq!(triples_b.len(), 1);

        let snap_a = ReplicaSnapshot {
            replica_id: "replica-a".to_owned(),
            logical_clock: clock_a,
            triples: triples_a,
        };
        let snap_b = ReplicaSnapshot {
            replica_id: "replica-b".to_owned(),
            logical_clock: clock_b,
            triples: triples_b,
        };

        let rec_ab = reconcile_app_snapshots(app, &snap_a, &snap_b);
        let rec_ba = reconcile_app_snapshots(app, &snap_b, &snap_a);
        prop_assert_eq!(&rec_ab.triples, &rec_ba.triples);
        prop_assert_eq!(&rec_ab.conflicts, &rec_ba.conflicts);

        if val_a != val_b {
            prop_assert_eq!(rec_ab.conflicts.len(), 1);
            prop_assert!(
                rec_ab
                    .triples
                    .iter()
                    .any(|t: &ParsedTriple| t.predicate == CONFLICT_PREDICATE)
            );
        } else {
            prop_assert!(rec_ab.conflicts.is_empty());
        }
    }

    /// `DocumentRef` enforces NFC and `MAX_MEDIA_TYPE_BYTES` bounds, verifies
    /// content length and BLAKE3 hash parity with `blob_hash`, and distinguishes
    /// `DOCUMENT_KIND` from `REMOVAL_KIND`.
    #[test]
    fn prop_document_ref_media_type_bounds_verify_content_and_hash_parity(
        subtype in "[a-z0-9.+-]{1,24}",
        payload in prop::collection::vec(any::<u8>(), 1..256),
        flip_idx in 0usize..256,
    ) {
        prop_assert!(is_document_kind(DOCUMENT_KIND));
        prop_assert!(!is_document_kind(REMOVAL_KIND));
        prop_assert!(is_removal_kind(REMOVAL_KIND));
        prop_assert!(!is_removal_kind(DOCUMENT_KIND));

        let media = format!("application/{subtype}");
        let doc = DocumentRef::for_bytes(&media, &payload)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(doc.check(), Ok(()));
        prop_assert_eq!(doc.verify_content(&payload), Ok(()));
        prop_assert_eq!(doc.size, payload.len() as u64);
        let hash = doc.blob_hash();
        prop_assert_eq!(hash.as_bytes(), doc.content.as_bytes());

        // Size mismatch must return DocumentError::Size.
        let mut longer = payload.clone();
        longer.push(0xAA);
        { let __pa = matches!(
            doc.verify_content(&longer),
            Err(DocumentError::Size { .. })
        ); prop_assert!(__pa); };

        // Same-length byte flip must return DocumentError::Hash.
        let mut mutated = payload.clone();
        let pos = flip_idx % mutated.len();
        mutated[pos] ^= 0xFF;
        prop_assert_eq!(doc.verify_content(&mutated), Err(DocumentError::Hash));

        // Invalid media types: empty, non-NFC, and over MAX_MEDIA_TYPE_BYTES.
        { let __pa = matches!(
            DocumentRef::for_bytes("", &payload),
            Err(DocumentError::MediaType(_))
        ); prop_assert!(__pa); };
        { let __pa = matches!(
            DocumentRef::for_bytes("text/cafe\u{0301}", &payload),
            Err(DocumentError::MediaType(_))
        ); prop_assert!(__pa); };
        let over_media = "a".repeat(MAX_MEDIA_TYPE_BYTES + 1);
        { let __pa = matches!(
            DocumentRef::for_bytes(&over_media, &payload),
            Err(DocumentError::MediaType(_))
        ); prop_assert!(__pa); };
    }

    /// `CollectionManifest::plan` deduplicates by content keeping the larger size,
    /// sorts largest-first, refuses deletes in `NoDelete` mode, and reclaims after
    /// `grace_ticks` in `Delete` mode.
    #[test]
    fn prop_gc_manifest_plan_ordering_dedup_and_no_delete_vs_delete_mode(
        blobs in prop::collection::vec(
            (prop::collection::vec(any::<u8>(), 1..64), 1u64..10_000),
            1..=6,
        ),
        grace_ticks in 1u64..100,
    ) {
        let mut unique_cids = BTreeSet::new();
        let mut auth_no_del = GenerationAuthority::new();
        let mut auth_del = proven_authority();
        let mut store_no_del = MemoryObjectStore::new();
        let mut store_del = MemoryObjectStore::new();
        let mut candidates = Vec::new();
        let mut expected_bytes = 0u64;

        for (idx, (bytes, size)) in blobs.iter().enumerate() {
            let doc = DocumentRef::for_bytes("application/octet-stream", bytes)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            let cid = canonical_from_doc(&doc, idx as u8);
            if unique_cids.insert(cid) {
                let k1 = auth_no_del
                    .register(cid)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                let k2 = auth_del
                    .register(cid)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                store_no_del.put(k1, *size);
                store_del.put(k2, *size);
                expected_bytes += *size;
                candidates.push(Candidate {
                    content: cid,
                    bytes: *size,
                    basis: CollectionBasis::Unreferenced,
                });
                // Propose a smaller duplicate of the same content; larger size must win.
                candidates.push(Candidate {
                    content: cid,
                    bytes: size.saturating_sub(1),
                    basis: CollectionBasis::Unreferenced,
                });
            }
        }
        prop_assume!(!candidates.is_empty());

        let wide = Budget {
            objects: usize::MAX,
            bytes: u64::MAX,
        };

        // Unproven authority -> CollectorMode::NoDelete.
        let mut plan_no_del = CollectionManifest::plan(&auth_no_del, &candidates, grace_ticks);
        prop_assert_eq!(plan_no_del.schema, MANIFEST_SCHEMA);
        prop_assert_eq!(plan_no_del.mode, CollectorMode::NoDelete);
        prop_assert_eq!(plan_no_del.entries.len(), unique_cids.len());
        prop_assert!(
            plan_no_del
                .entries
                .windows(2)
                .all(|w| w[0].candidate.bytes >= w[1].candidate.bytes)
        );
        let no_del_report = plan_no_del.step(&mut auth_no_del, &mut store_no_del, 10, wide);
        prop_assert_eq!(no_del_report.would_reclaim_bytes, expected_bytes);
        prop_assert!(store_no_del.deletes_issued().is_empty());
        prop_assert_eq!(store_no_del.stored_bytes(), expected_bytes);

        // Proven authority -> CollectorMode::Delete.
        let mut plan_del = CollectionManifest::plan(&auth_del, &candidates, grace_ticks);
        prop_assert_eq!(plan_del.mode, CollectorMode::Delete);

        // Step 1 at t=100 fences all candidates.
        let r1 = plan_del.step(&mut auth_del, &mut store_del, 100, wide);
        prop_assert_eq!(r1.fenced, unique_cids.len());
        prop_assert!(store_del.deletes_issued().is_empty());

        // Step 2 inside grace window deletes nothing.
        let r2 = plan_del.step(&mut auth_del, &mut store_del, 100 + grace_ticks - 1, wide);
        prop_assert_eq!(r2.waiting_grace, unique_cids.len());
        prop_assert!(store_del.deletes_issued().is_empty());

        // Step 3 at grace expiry reclaims everything.
        let r3 = plan_del.step(&mut auth_del, &mut store_del, 100 + grace_ticks, wide);
        prop_assert!(plan_del.is_complete());
        prop_assert_eq!(
            r3.reclaimed.get(&CollectionBasis::Unreferenced).copied().unwrap_or(0),
            unique_cids.len()
        );
        prop_assert_eq!(
            r3.reclaimed_bytes
                .get(&CollectionBasis::Unreferenced)
                .copied()
                .unwrap_or(0),
            expected_bytes
        );
        prop_assert_eq!(store_del.stored_bytes(), 0);
    }

    /// Stepping a `CollectionManifest` under small object budgets converges cleanly
    /// to completion and reclaims every registered candidate's bytes.
    #[test]
    fn prop_gc_budget_bounds_and_resumable_stepping_convergence(
        sizes in prop::collection::vec(10u64..5_000, 2..=8),
        grace_ticks in 1u64..20,
        step_objects in 1usize..=3,
    ) {
        let mut auth = proven_authority();
        let mut store = MemoryObjectStore::new();
        let mut candidates = Vec::new();
        let mut total_bytes = 0u64;

        for (idx, &sz) in sizes.iter().enumerate() {
            let mut content_id = [0u8; 32];
            content_id[0] = (idx + 1) as u8;
            let mut payload_id = [0u8; 32];
            payload_id[0] = (idx + 101) as u8;
            let cid = CanonicalId {
                content_id,
                payload_id,
            };
            let key = auth
                .register(cid)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            store.put(key, sz);
            total_bytes += sz;
            candidates.push(Candidate {
                content: cid,
                bytes: sz,
                basis: CollectionBasis::AdminOverride,
            });
        }

        let mut manifest = CollectionManifest::plan(&auth, &candidates, grace_ticks);
        let budget = Budget {
            objects: step_objects,
            bytes: u64::MAX,
        };

        let mut now = 0u64;
        let mut reclaimed_objs = 0usize;
        let mut reclaimed_bytes = 0u64;
        for _ in 0..64 {
            if manifest.is_complete() {
                break;
            }
            let report = manifest.step(&mut auth, &mut store, now, budget);
            reclaimed_objs += report
                .reclaimed
                .get(&CollectionBasis::AdminOverride)
                .copied()
                .unwrap_or(0);
            reclaimed_bytes += report
                .reclaimed_bytes
                .get(&CollectionBasis::AdminOverride)
                .copied()
                .unwrap_or(0);
            now += grace_ticks;
        }

        prop_assert!(manifest.is_complete());
        prop_assert_eq!(reclaimed_objs, sizes.len());
        prop_assert_eq!(reclaimed_bytes, total_bytes);
        prop_assert_eq!(store.stored_bytes(), 0);
    }

    /// Unregistered GC candidates are immediately kept with `KeepReason::Unknown`,
    /// and `parse_app_graph_records` rejects lines exceeding `MAX_LINE_BYTES` or
    /// having bad tab-separated field counts.
    #[test]
    fn prop_gc_unknown_candidate_kept_and_app_graph_line_length_guard(
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        bytes in 1u64..10_000,
        app_idx in 0usize..4,
    ) {
        let auth = proven_authority();
        let cand = Candidate {
            content: CanonicalId {
                content_id,
                payload_id,
            },
            bytes,
            basis: CollectionBasis::Unreferenced,
        };
        let manifest = CollectionManifest::plan(&auth, &[cand], 10);
        prop_assert!(manifest.is_complete());
        prop_assert_eq!(manifest.entries.len(), 1);
        prop_assert_eq!(
            manifest.entries[0].state,
            CandidateState::Kept(KeepReason::Unknown)
        );
        prop_assert!(manifest.entries[0].state.is_terminal());

        let app = FlagshipApp::ALL[app_idx];
        let bad_fields = format!("{}x\tonly_two_fields", app.prefix());
        { let __pa = matches!(
            parse_app_graph_records(app, &bad_fields),
            Err(AppGraphSyncError::BadFieldCount { line: 1 })
        ); prop_assert!(__pa); };

        let filler = "a".repeat(MAX_LINE_BYTES);
        let over_line = format!("{}x\ttitle\t\"{filler}\"", app.prefix());
        { let __pa = matches!(
            parse_app_graph_records(app, &over_line),
            Err(AppGraphSyncError::LineTooLong { line: 1 })
        ); prop_assert!(__pa); };
    }
}
