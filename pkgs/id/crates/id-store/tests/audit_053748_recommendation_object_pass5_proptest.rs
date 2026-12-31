//! Pass-5 property-based audit suite for `id_store::recommendation_object` (run `053748`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-31T05:37:48Z
//! - Local timestamp: 2026-12-30T23:37:48-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-31T05:37:48Z|2026-12-30T23:37:48-06:00`
//! - Refs: #9084, #9140, #10173
//!
//! Invariants covered:
//! 1. Page envelope immutability (`Conflict`) on distinct signers for the same `(parent, position)`
//!    and `WrongParentSnapshotId` rejection across mismatched parent snapshots.
//! 2. Invalid page positions (off-boundary and past-end) and empty-tenant `ParentSpec` fail closed.
//! 3. Before/after `Comparison` reference fence protects both endpoints from `delete` (`Referenced`)
//!    and TTL `sweep`, releasing cleanly once and allowing full snapshot+page eviction afterward.
//! 4. `HistoryRecord` and snapshot lifecycles remain strictly decoupled and tenant-isolated.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_store::recommendation_object::{
    Candidate, Cursor, HistoryRecord, ParentSpec, RecommendationError, RecommendationObjects,
    RecommendationSnapshot, RetentionClass, RetentionPolicy, ranked,
};
use proptest::prelude::*;

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

fn arb_candidate() -> impl Strategy<Value = Candidate> {
    ("[a-z][a-z0-9_-]{0,10}", 0u64..50_000u64, 0u64..80u64).prop_map(
        |(id, score_micros, arrival_sequence)| Candidate {
            id,
            score_micros,
            arrival_sequence,
        },
    )
}

fn arb_unique_candidates(min_len: usize, max_len: usize) -> impl Strategy<Value = Vec<Candidate>> {
    prop::collection::vec(arb_candidate(), min_len..=max_len).prop_map(|items| {
        let mut seen = BTreeSet::new();
        items
            .into_iter()
            .filter(|c| seen.insert(c.id.clone()))
            .collect()
    })
}

fn make_spec(
    tenant: &str,
    subject: &str,
    input_ref: &str,
    created_at: u64,
    cutoff: u64,
    page_size: u64,
    candidates: Vec<Candidate>,
    retention: RetentionClass,
) -> ParentSpec {
    ParentSpec {
        tenant: tenant.to_owned(),
        subject: subject.to_owned(),
        input_ref: input_ref.to_owned(),
        algorithm: "rank-pass5".to_owned(),
        model_version: "2026.12.31".to_owned(),
        created_at,
        cutoff_sequence: cutoff,
        page_size,
        candidates,
        provenance: "audit-053748".to_owned(),
        retention,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Distinct page envelopes for the same `(parent, position)` must conflict
    /// without overwriting the admitted page, and cursors/envelopes from another
    /// parent must fail with `WrongParentSnapshotId`.
    #[test]
    fn prop_page_envelope_conflict_and_wrong_parent_rejection(
        candidates in arb_unique_candidates(1, 16),
        cutoff in 0u64..80u64,
        page_size in 1u64..=5u64,
        key_a_seed in any::<[u8; 32]>(),
        key_b_seed in any::<[u8; 32]>(),
    ) {
        prop_assume!(key_a_seed != key_b_seed);
        let key_a = SigningKey::from_bytes(&key_a_seed);
        let key_b = SigningKey::from_bytes(&key_b_seed);
        let dispatch = ProfileDispatch::default();

        let spec_a = make_spec(
            "tenant-a",
            "subj-a",
            "hist-a",
            1_000,
            cutoff,
            page_size,
            candidates.clone(),
            RetentionClass::HotIntermediate,
        );
        let spec_b = make_spec(
            "tenant-a",
            "subj-b",
            "hist-b",
            1_001,
            cutoff,
            page_size,
            candidates,
            RetentionClass::HotIntermediate,
        );
        let snap_a = RecommendationSnapshot::sign(spec_a, "signer-a", &key_a).map_err(err_case)?;
        let snap_b = RecommendationSnapshot::sign(spec_b, "signer-b", &key_b).map_err(err_case)?;
        prop_assert_ne!(snap_a.id, snap_b.id);

        let page_a1 = snap_a
            .sign_page(snap_a.first_cursor(), "signer-a", &key_a)
            .map_err(err_case)?;
        let page_a2 = snap_a
            .sign_page(snap_a.first_cursor(), "signer-b", &key_b)
            .map_err(err_case)?;
        prop_assert_ne!(page_a1.envelope_id, page_a2.envelope_id);

        // Cross-parent cursor and envelope verification fail with WrongParentSnapshotId.
        prop_assert_eq!(
            snap_a.sign_page(snap_b.first_cursor(), "signer-a", &key_a),
            Err(RecommendationError::WrongParentSnapshotId)
        );
        let page_b = snap_b
            .sign_page(snap_b.first_cursor(), "signer-b", &key_b)
            .map_err(err_case)?;
        prop_assert_eq!(
            snap_a.verify_page(page_b.envelope, &dispatch),
            Err(RecommendationError::WrongParentSnapshotId)
        );

        let policy = RetentionPolicy {
            hot_intermediate_ttl: 300,
            comparison_ttl: 3_600,
            history_ttl: 600,
        };
        let mut store = RecommendationObjects::new(policy);
        let first_cursor = snap_a.first_cursor();
        store.admit_parent(snap_a.envelope).map_err(err_case)?;

        let admitted = store.admit_page(page_a1.envelope).map_err(err_case)?;
        prop_assert_eq!(admitted, page_a1.envelope_id);
        prop_assert_eq!(
            store.admit_page(page_a2.envelope),
            Err(RecommendationError::Conflict)
        );
        let stored_page = store
            .page("tenant-a", first_cursor)
            .map_err(err_case)?;
        prop_assert_eq!(stored_page.map(|p| p.envelope_id), Some(page_a1.envelope_id));
    }

    /// Off-boundary and past-end page positions must fail with `InvalidPagePosition`,
    /// and empty-tenant `ParentSpec` must fail with `Malformed`.
    #[test]
    fn prop_invalid_page_positions_and_empty_tenant_fail_closed(
        candidates in arb_unique_candidates(2, 18),
        cutoff in 0u64..80u64,
        page_size in 2u64..=6u64,
        offset in 1u64..=5u64,
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);

        let empty_tenant = make_spec(
            "",
            "subj",
            "hist",
            1_000,
            cutoff,
            page_size,
            candidates.clone(),
            RetentionClass::HotIntermediate,
        );
        prop_assert!(matches!(
            RecommendationSnapshot::sign(empty_tenant, "signer", &key),
            Err(RecommendationError::Malformed(_))
        ));

        let spec = make_spec(
            "tenant-bounds",
            "subj",
            "hist",
            1_000,
            cutoff,
            page_size,
            candidates.clone(),
            RetentionClass::HotIntermediate,
        );
        let snap = RecommendationSnapshot::sign(spec, "signer", &key).map_err(err_case)?;
        let ranked_len = u64::try_from(ranked(&candidates, cutoff).len()).unwrap_or(u64::MAX);

        let rem = offset % page_size;
        let off_boundary = if rem == 0 { 1 } else { rem };
        prop_assert_eq!(
            snap.page_content(off_boundary),
            Err(RecommendationError::InvalidPagePosition)
        );

        let past_end = ranked_len
            .saturating_add(page_size)
            .saturating_sub(ranked_len % page_size);
        prop_assert_eq!(
            snap.page_content(past_end),
            Err(RecommendationError::InvalidPagePosition)
        );

        let mut store = RecommendationObjects::new(RetentionPolicy {
            hot_intermediate_ttl: 100,
            comparison_ttl: 200,
            history_ttl: 300,
        });
        store.admit_parent(snap.envelope).map_err(err_case)?;
        prop_assert_eq!(
            store.page(
                "tenant-bounds",
                Cursor {
                    parent: snap.id,
                    position: off_boundary,
                }
            ),
            Err(RecommendationError::InvalidPagePosition)
        );
        prop_assert_eq!(
            store.page(
                "tenant-bounds",
                Cursor {
                    parent: snap.id,
                    position: past_end,
                }
            ),
            Err(RecommendationError::InvalidPagePosition)
        );
    }

    /// A recorded before/after `Comparison` protects both snapshots from explicit
    /// deletion and TTL sweep until released; releasing is idempotent and unblocks
    /// full eviction of both snapshots and their admitted pages.
    #[test]
    fn prop_comparison_reference_fence_blocks_both_endpoints_until_release(
        candidates in arb_unique_candidates(1, 10),
        created_at in 100u64..10_000u64,
        ttl in 10u64..500u64,
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let snap_before = RecommendationSnapshot::sign(
            make_spec(
                "tenant-cmp",
                "subj-1",
                "hist-1",
                created_at,
                80,
                4,
                candidates.clone(),
                RetentionClass::Comparison,
            ),
            "signer",
            &key,
        )
        .map_err(err_case)?;
        let snap_after = RecommendationSnapshot::sign(
            make_spec(
                "tenant-cmp",
                "subj-2",
                "hist-2",
                created_at,
                80,
                4,
                candidates,
                RetentionClass::Comparison,
            ),
            "signer",
            &key,
        )
        .map_err(err_case)?;

        let page_before = snap_before
            .sign_page(snap_before.first_cursor(), "signer", &key)
            .map_err(err_case)?;
        let page_after = snap_after
            .sign_page(snap_after.first_cursor(), "signer", &key)
            .map_err(err_case)?;

        let mut store = RecommendationObjects::new(RetentionPolicy {
            hot_intermediate_ttl: ttl,
            comparison_ttl: ttl,
            history_ttl: ttl,
        });
        let id_before = store.admit_parent(snap_before.envelope).map_err(err_case)?;
        let id_after = store.admit_parent(snap_after.envelope).map_err(err_case)?;
        store.admit_page(page_before.envelope).map_err(err_case)?;
        store.admit_page(page_after.envelope).map_err(err_case)?;

        let cmp = store
            .compare("tenant-cmp", &id_before, &id_after)
            .map_err(err_case)?;

        // Both endpoints are fenced from delete and from TTL sweep.
        prop_assert_eq!(
            store.delete("tenant-cmp", &id_before),
            Err(RecommendationError::Referenced)
        );
        prop_assert_eq!(
            store.delete("tenant-cmp", &id_after),
            Err(RecommendationError::Referenced)
        );
        let expired_now = created_at.saturating_add(ttl).saturating_add(1);
        let blocked_sweep = store.sweep(expired_now);
        prop_assert!(blocked_sweep.snapshots.is_empty());
        prop_assert_eq!(blocked_sweep.pages, 0);
        prop_assert_eq!(store.snapshot_count(), 2);

        // Release returns true once, false thereafter, and unblocks sweep.
        prop_assert!(store.release_comparison(&cmp));
        prop_assert!(!store.release_comparison(&cmp));

        let cleared_sweep = store.sweep(expired_now);
        prop_assert_eq!(cleared_sweep.snapshots.len(), 2);
        prop_assert_eq!(cleared_sweep.pages, 2);
        prop_assert_eq!(store.snapshot_count(), 0);
        prop_assert_eq!(store.page_count(&id_before), 0);
        prop_assert_eq!(store.page_count(&id_after), 0);
    }

    /// History records and recommendation snapshots remain strictly decoupled
    /// under deletion and enforce tenant isolation.
    #[test]
    fn prop_history_and_snapshot_lifecycles_stay_strictly_decoupled(
        candidates in arb_unique_candidates(1, 8),
        created_at in 1_000u64..20_000u64,
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let snap = RecommendationSnapshot::sign(
            make_spec(
                "tenant-owner",
                "subj-h",
                "hist-ref-1",
                created_at,
                80,
                3,
                candidates,
                RetentionClass::HotIntermediate,
            ),
            "signer",
            &key,
        )
        .map_err(err_case)?;
        let page = snap
            .sign_page(snap.first_cursor(), "signer", &key)
            .map_err(err_case)?;

        let mut store = RecommendationObjects::new(RetentionPolicy {
            hot_intermediate_ttl: 100,
            comparison_ttl: 500,
            history_ttl: 1_000,
        });
        let snap_id = store.admit_parent(snap.envelope).map_err(err_case)?;
        store.admit_page(page.envelope).map_err(err_case)?;
        store.record_history(
            "hist-id-1",
            HistoryRecord {
                tenant: "tenant-owner".to_owned(),
                input_ref: "hist-ref-1".to_owned(),
                created_at,
            },
        );

        // Cross-tenant history access and deletion are unauthorized.
        prop_assert_eq!(
            store.history("tenant-other", "hist-id-1"),
            Err(RecommendationError::Unauthorized)
        );
        prop_assert_eq!(
            store.delete_history("tenant-other", "hist-id-1"),
            Err(RecommendationError::Unauthorized)
        );

        // Deleting history never touches the snapshot or its pages.
        store
            .delete_history("tenant-owner", "hist-id-1")
            .map_err(err_case)?;
        prop_assert_eq!(
            store.history("tenant-owner", "hist-id-1"),
            Err(RecommendationError::NotFound)
        );
        prop_assert!(store.snapshot("tenant-owner", &snap_id).is_ok());
        prop_assert_eq!(store.page_count(&snap_id), 1);

        // Re-record history, delete snapshot, and verify history stays intact.
        store.record_history(
            "hist-id-2",
            HistoryRecord {
                tenant: "tenant-owner".to_owned(),
                input_ref: "hist-ref-1".to_owned(),
                created_at,
            },
        );
        let removed_pages = store.delete("tenant-owner", &snap_id).map_err(err_case)?;
        prop_assert_eq!(removed_pages, 1);
        prop_assert_eq!(store.snapshot_count(), 0);
        let kept = store.history("tenant-owner", "hist-id-2").map_err(err_case)?;
        prop_assert_eq!(kept.input_ref.as_str(), "hist-ref-1");
    }
}
