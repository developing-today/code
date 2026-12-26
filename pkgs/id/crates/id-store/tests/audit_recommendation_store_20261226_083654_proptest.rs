//! Property-based tests for [`id_store::recommendation_store`].
//!
//! Audit producer batch: `id-store-audit-recommendation-store-20261226-083654-v1`
//! Audited module: `pkgs/id/crates/id-store/src/recommendation_store.rs`
//! Issue references: Refs #10189, Refs #9140, Refs #4405

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use proptest::prelude::*;

use id_store::recommendation_object::{
    Candidate, Cursor, HistoryRecord, ParentSpec, RecommendationError, RecommendationSnapshot,
    RetentionClass, RetentionPolicy, SnapshotId,
};
use id_store::recommendation_store::{
    IdempotencyKey, MemoryBackend, Principal, RecommendationStore, StoreError,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn user_principal(tenant: &str) -> Principal {
    Principal {
        tenant: tenant.to_owned(),
        id: "user-1".to_owned(),
        admin: false,
    }
}

fn admin_principal(tenant: &str) -> Principal {
    Principal {
        tenant: tenant.to_owned(),
        id: "admin-1".to_owned(),
        admin: true,
    }
}

fn idem(label: &str) -> IdempotencyKey {
    IdempotencyKey(label.to_owned())
}

fn build_candidates(scores: &[(u64, u64)]) -> Vec<Candidate> {
    scores
        .iter()
        .enumerate()
        .map(|(idx, (score_micros, arrival_sequence))| Candidate {
            id: format!("cand-{idx:02}"),
            score_micros: *score_micros,
            arrival_sequence: *arrival_sequence,
        })
        .collect()
}

fn make_parent_spec(
    tenant: &str,
    model_version: &str,
    created_at: u64,
    cutoff_sequence: u64,
    page_size: usize,
    retention: RetentionClass,
    candidates: Vec<Candidate>,
) -> ParentSpec {
    ParentSpec {
        tenant: tenant.to_owned(),
        subject: "user-1".to_owned(),
        input_ref: "history:q-prop".to_owned(),
        algorithm: "score-desc-id-asc-v1".to_owned(),
        model_version: model_version.to_owned(),
        created_at,
        cutoff_sequence,
        page_size,
        candidates,
        provenance: "ranker@prop-node".to_owned(),
        retention,
    }
}

fn admit_snapshot_and_pages(
    store: &mut RecommendationStore<MemoryBackend>,
    principal: &Principal,
    parent: &RecommendationSnapshot,
    signer: &SigningKey,
) -> Result<(SnapshotId, usize), String> {
    let id = store
        .admit_parent(principal, parent.envelope.clone())
        .map_err(|err| format!("admit_parent failed: {err}"))?;
    let mut cursor = Some(parent.first_cursor());
    let mut page_count = 0usize;
    while let Some(next) = cursor {
        let page = parent
            .sign_page(next, "ranker", signer)
            .map_err(|err| format!("sign_page failed: {err}"))?;
        store
            .admit_page(principal, page.envelope.clone())
            .map_err(|err| format!("admit_page failed: {err}"))?;
        page_count = page_count.saturating_add(1);
        cursor = page.next_cursor();
    }
    Ok((id, page_count))
}

fn arb_candidates() -> impl Strategy<Value = Vec<(u64, u64)>> {
    prop::collection::vec((0u64..10_000, 1u64..20), 1..=8)
}

fn arb_retention_class() -> impl Strategy<Value = RetentionClass> {
    prop_oneof![
        Just(RetentionClass::HotIntermediate),
        Just(RetentionClass::Comparison),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Admitting a parent snapshot and all of its signed pages is idempotent
    /// on replay and round-trips identically across store reopen.
    #[test]
    fn prop_parent_and_pages_round_trip_across_reopen(
        seed in any::<u8>(),
        created_at in 1u64..1_000_000,
        cutoff_sequence in 5u64..25,
        page_size in 1usize..=4,
        retention in arb_retention_class(),
        raw_candidates in arb_candidates(),
    ) {
        let policy = RetentionPolicy {
            hot_intermediate_ttl: 60,
            comparison_ttl: 3_600,
            history_ttl: 600,
        };
        let principal = user_principal("tenant-alpha");
        let signer = signing_key(seed);
        let spec = make_parent_spec(
            "tenant-alpha",
            "ranker-v1",
            created_at,
            cutoff_sequence,
            page_size,
            retention,
            build_candidates(&raw_candidates),
        );
        let parent = RecommendationSnapshot::sign(spec, "ranker", &signer)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;

        let mut store = RecommendationStore::open(MemoryBackend::new(), policy);
        let (id, expected_pages) = admit_snapshot_and_pages(&mut store, &principal, &parent, &signer)
            .map_err(TestCaseError::fail)?;

        // Re-admitting the same parent envelope must be idempotent.
        let replay_id = store
            .admit_parent(&principal, parent.envelope.clone())
            .map_err(|err| TestCaseError::fail(format!("replay admit_parent failed: {err}")))?;
        prop_assert_eq!(replay_id, id.clone());

        // Reopen over the same backend and confirm snapshot + pages survive intact.
        let reopened = RecommendationStore::open(store.into_backend(), policy);
        let fetched_parent = reopened
            .snapshot(&principal, &id)
            .map_err(|err| TestCaseError::fail(format!("snapshot read failed: {err}")))?;
        prop_assert_eq!(fetched_parent.id, id.clone());
        prop_assert_eq!(fetched_parent.spec.created_at, created_at);
        prop_assert_eq!(fetched_parent.spec.cutoff_sequence, cutoff_sequence);

        let fetched_pages = reopened
            .pages(&principal, &id)
            .map_err(|err| TestCaseError::fail(format!("pages read failed: {err}")))?;
        prop_assert_eq!(fetched_pages.len(), expected_pages);

        for page in &fetched_pages {
            let cursor = Cursor {
                parent: page.parent,
                position: page.content.position,
            };
            let via_cursor = reopened
                .page(&principal, cursor)
                .map_err(|err| TestCaseError::fail(format!("page(cursor) failed: {err}")))?
                .ok_or_else(|| TestCaseError::fail("expected admitted page for cursor"))?;
            prop_assert_eq!(via_cursor.content, page.content.clone());
        }
    }

    /// Cross-tenant principals are isolated from reading or mutating another
    /// tenant's snapshots and history, and non-admin principals are rejected on
    /// admin-only operations.
    #[test]
    fn prop_tenant_isolation_and_principal_authorization(
        seed in any::<u8>(),
        created_at in 1u64..100_000,
        raw_candidates in arb_candidates(),
    ) {
        let policy = RetentionPolicy {
            hot_intermediate_ttl: 60,
            comparison_ttl: 3_600,
            history_ttl: 600,
        };
        let signer = signing_key(seed);
        let owner_user = user_principal("tenant-a");
        let owner_admin = admin_principal("tenant-a");
        let foreign_user = user_principal("tenant-b");
        let foreign_admin = admin_principal("tenant-b");

        let spec = make_parent_spec(
            "tenant-a",
            "ranker-v1",
            created_at,
            20,
            2,
            RetentionClass::Comparison,
            build_candidates(&raw_candidates),
        );
        let parent = RecommendationSnapshot::sign(spec, "ranker", &signer)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;

        let mut store = RecommendationStore::open(MemoryBackend::new(), policy);
        // Foreign tenant cannot admit tenant-a's envelope.
        prop_assert_eq!(
            store.admit_parent(&foreign_user, parent.envelope.clone()),
            Err(StoreError::Unauthorized)
        );
        prop_assert_eq!(
            store.admit_parent(&foreign_admin, parent.envelope.clone()),
            Err(StoreError::Unauthorized)
        );

        let (id, _) = admit_snapshot_and_pages(&mut store, &owner_user, &parent, &signer)
            .map_err(TestCaseError::fail)?;

        // Foreign principals cannot read tenant-a's snapshot, pages, or hold.
        prop_assert_eq!(store.snapshot(&foreign_user, &id), Err(StoreError::NotFound));
        prop_assert_eq!(store.snapshot(&foreign_admin, &id), Err(StoreError::NotFound));
        prop_assert_eq!(store.pages(&foreign_user, &id), Err(StoreError::NotFound));
        prop_assert_eq!(store.legal_hold(&foreign_admin, &id), Err(StoreError::NotFound));

        // Non-admin in the same tenant cannot set legal hold or delete.
        prop_assert_eq!(
            store.set_legal_hold(&owner_user, &idem("h1"), &id, true, None),
            Err(StoreError::Unauthorized)
        );
        prop_assert_eq!(
            store.delete(&owner_user, &idem("d1"), &id),
            Err(StoreError::Unauthorized)
        );

        // History isolation across tenants.
        let history = HistoryRecord {
            tenant: "tenant-a".to_owned(),
            input_ref: "history:q-prop".to_owned(),
            created_at,
        };
        prop_assert_eq!(
            store.record_history(&foreign_user, "q-prop", &history),
            Err(StoreError::Unauthorized)
        );
        store
            .record_history(&owner_admin, "q-prop", &history)
            .map_err(|err| TestCaseError::fail(format!("record_history failed: {err}")))?;
        prop_assert_eq!(
            store.history(&foreign_admin, "q-prop"),
            Err(StoreError::NotFound)
        );
    }

    /// Legal hold CAS generations advance monotonically, enforce idempotency
    /// replay vs. conflict, reject stale generations, block delete/sweep while
    /// held, and allow sweep after release.
    #[test]
    fn prop_legal_hold_cas_idempotency_and_sweep_protection(
        seed in any::<u8>(),
        created_at in 1u64..100_000,
        hot_ttl in 10u64..500,
        raw_candidates in arb_candidates(),
    ) {
        let policy = RetentionPolicy {
            hot_intermediate_ttl: hot_ttl,
            comparison_ttl: hot_ttl.saturating_mul(10),
            history_ttl: hot_ttl.saturating_mul(2),
        };
        let signer = signing_key(seed);
        let operator = admin_principal("tenant-a");
        let spec = make_parent_spec(
            "tenant-a",
            "ranker-v1",
            created_at,
            20,
            2,
            RetentionClass::HotIntermediate,
            build_candidates(&raw_candidates),
        );
        let parent = RecommendationSnapshot::sign(spec, "ranker", &signer)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;

        let mut store = RecommendationStore::open(MemoryBackend::new(), policy);
        let (id, _) = admit_snapshot_and_pages(&mut store, &operator, &parent, &signer)
            .map_err(TestCaseError::fail)?;

        // Initial hold state is unheld with generation None.
        let initial = store
            .legal_hold(&operator, &id)
            .map_err(|err| TestCaseError::fail(format!("legal_hold failed: {err}")))?;
        prop_assert!(!initial.held);
        prop_assert_eq!(initial.generation, None);

        // Place hold, replay with same key, and check conflict on mismatched payload.
        let gen1 = store
            .set_legal_hold(&operator, &idem("hold-place"), &id, true, None)
            .map_err(|err| TestCaseError::fail(format!("set_legal_hold(true) failed: {err}")))?;
        let gen1_replay = store
            .set_legal_hold(&operator, &idem("hold-place"), &id, true, None)
            .map_err(|err| TestCaseError::fail(format!("replay set_legal_hold failed: {err}")))?;
        prop_assert_eq!(gen1_replay, gen1);
        prop_assert_eq!(
            store.set_legal_hold(&operator, &idem("hold-place"), &id, false, Some(gen1)),
            Err(StoreError::Conflict)
        );

        // Stale generation is rejected.
        prop_assert_eq!(
            store.set_legal_hold(&operator, &idem("hold-stale"), &id, false, None),
            Err(StoreError::Stale)
        );

        // Held snapshot cannot be deleted or swept past TTL.
        prop_assert_eq!(
            store.delete(&operator, &idem("del-held"), &id),
            Err(StoreError::Rejected(RecommendationError::LegalHold))
        );
        let far_future = created_at.saturating_add(hot_ttl).saturating_add(1_000);
        let held_sweep = store
            .sweep(far_future)
            .map_err(|err| TestCaseError::fail(format!("sweep while held failed: {err}")))?;
        prop_assert!(held_sweep.snapshots.is_empty());

        // Release with current generation and verify sweep now reclaims the snapshot.
        let gen2 = store
            .set_legal_hold(&operator, &idem("hold-release"), &id, false, Some(gen1))
            .map_err(|err| TestCaseError::fail(format!("release hold failed: {err}")))?;
        prop_assert!(gen2 > gen1);

        let after_release = store
            .sweep(far_future)
            .map_err(|err| TestCaseError::fail(format!("sweep after release failed: {err}")))?;
        prop_assert_eq!(after_release.snapshots, vec![id]);
    }

    /// Recorded comparisons produce sorted, exact rank-change diffs, protect
    /// both snapshots from deletion and sweep, and release cleanly.
    #[test]
    fn prop_compare_before_after_rank_changes_and_reference_protection(
        seed in any::<u8>(),
        created_at in 1u64..100_000,
        before_raw in arb_candidates(),
        after_raw in arb_candidates(),
    ) {
        let policy = RetentionPolicy {
            hot_intermediate_ttl: 60,
            comparison_ttl: 3_600,
            history_ttl: 600,
        };
        let signer = signing_key(seed);
        let operator = admin_principal("tenant-a");

        let before_spec = make_parent_spec(
            "tenant-a",
            "ranker-v1",
            created_at,
            20,
            2,
            RetentionClass::Comparison,
            build_candidates(&before_raw),
        );
        let after_spec = make_parent_spec(
            "tenant-a",
            "ranker-v2",
            created_at.saturating_add(10),
            20,
            2,
            RetentionClass::Comparison,
            build_candidates(&after_raw),
        );
        let before = RecommendationSnapshot::sign(before_spec, "ranker", &signer)
            .map_err(|err| TestCaseError::fail(format!("sign before failed: {err}")))?;
        let after = RecommendationSnapshot::sign(after_spec, "ranker", &signer)
            .map_err(|err| TestCaseError::fail(format!("sign after failed: {err}")))?;

        let mut store = RecommendationStore::open(MemoryBackend::new(), policy);
        let (before_id, before_pages) =
            admit_snapshot_and_pages(&mut store, &operator, &before, &signer)
                .map_err(TestCaseError::fail)?;
        let (after_id, after_pages) =
            admit_snapshot_and_pages(&mut store, &operator, &after, &signer)
                .map_err(TestCaseError::fail)?;

        let cmp_id = store
            .compare(&operator, &idem("cmp-key"), &before_id, &after_id)
            .map_err(|err| TestCaseError::fail(format!("compare failed: {err}")))?;
        // Idempotent replay returns the same comparison ID.
        let cmp_replay = store
            .compare(&operator, &idem("cmp-key"), &before_id, &after_id)
            .map_err(|err| TestCaseError::fail(format!("compare replay failed: {err}")))?;
        prop_assert_eq!(cmp_replay, cmp_id.clone());

        let view = store
            .before_after(&operator, &cmp_id)
            .map_err(|err| TestCaseError::fail(format!("before_after failed: {err}")))?;
        prop_assert!(view.before.complete);
        prop_assert!(view.after.complete);

        // Rank changes are strictly ordered by candidate ID and reflect actual rank diffs.
        for pair in view.changes.windows(2) {
            prop_assert!(pair[0].id < pair[1].id);
        }
        for change in &view.changes {
            prop_assert_ne!(change.before, change.after);
            if let Some(pos) = change.before {
                let candidate = view.before.ranked.get(pos);
                prop_assert_eq!(candidate.map(|c| c.id.as_str()), Some(change.id.as_str()));
            }
            if let Some(pos) = change.after {
                let candidate = view.after.ranked.get(pos);
                prop_assert_eq!(candidate.map(|c| c.id.as_str()), Some(change.id.as_str()));
            }
        }

        // Compared snapshots cannot be deleted or swept until released.
        prop_assert_eq!(
            store.delete(&operator, &idem("del-before"), &before_id),
            Err(StoreError::Rejected(RecommendationError::Referenced))
        );
        let far_future = created_at.saturating_add(100_000);
        let blocked_sweep = store
            .sweep(far_future)
            .map_err(|err| TestCaseError::fail(format!("blocked sweep failed: {err}")))?;
        prop_assert!(blocked_sweep.snapshots.is_empty());

        let released = store
            .release_comparison(&operator, &idem("rel-cmp"), &cmp_id)
            .map_err(|err| TestCaseError::fail(format!("release_comparison failed: {err}")))?;
        prop_assert!(released);
        prop_assert_eq!(
            store.before_after(&operator, &cmp_id),
            Err(StoreError::NotFound)
        );

        let final_sweep = store
            .sweep(far_future)
            .map_err(|err| TestCaseError::fail(format!("final sweep failed: {err}")))?;
        prop_assert_eq!(final_sweep.snapshots.len(), 2);
        let expected_total_pages = u64::try_from(before_pages.saturating_add(after_pages))
            .map_err(|err| TestCaseError::fail(format!("page count overflow: {err}")))?;
        prop_assert_eq!(final_sweep.pages, expected_total_pages);
    }

    /// Sweep respects independent TTL clocks for HotIntermediate snapshots,
    /// HistoryRecord entries, and Comparison snapshots without cross-deletion.
    #[test]
    fn prop_sweep_ttls_and_history_clock_isolation(
        seed in any::<u8>(),
        created_at in 10u64..100_000,
        hot_ttl in 10u64..200,
        hist_extra in 10u64..300,
        comp_extra in 10u64..500,
        raw_candidates in arb_candidates(),
    ) {
        let history_ttl = hot_ttl.saturating_add(hist_extra);
        let comparison_ttl = history_ttl.saturating_add(comp_extra);
        let policy = RetentionPolicy {
            hot_intermediate_ttl: hot_ttl,
            comparison_ttl,
            history_ttl,
        };
        let signer = signing_key(seed);
        let principal = user_principal("tenant-a");

        let hot_spec = make_parent_spec(
            "tenant-a",
            "ranker-hot",
            created_at,
            20,
            2,
            RetentionClass::HotIntermediate,
            build_candidates(&raw_candidates),
        );
        let comp_spec = make_parent_spec(
            "tenant-a",
            "ranker-comp",
            created_at,
            20,
            2,
            RetentionClass::Comparison,
            build_candidates(&raw_candidates),
        );
        let hot = RecommendationSnapshot::sign(hot_spec, "ranker", &signer)
            .map_err(|err| TestCaseError::fail(format!("sign hot failed: {err}")))?;
        let comp = RecommendationSnapshot::sign(comp_spec, "ranker", &signer)
            .map_err(|err| TestCaseError::fail(format!("sign comp failed: {err}")))?;

        let mut store = RecommendationStore::open(MemoryBackend::new(), policy);
        let (hot_id, hot_pages) = admit_snapshot_and_pages(&mut store, &principal, &hot, &signer)
            .map_err(TestCaseError::fail)?;
        let (comp_id, _) = admit_snapshot_and_pages(&mut store, &principal, &comp, &signer)
            .map_err(TestCaseError::fail)?;

        let history = HistoryRecord {
            tenant: "tenant-a".to_owned(),
            input_ref: "history:q-prop".to_owned(),
            created_at,
        };
        store
            .record_history(&principal, "q-prop", &history)
            .map_err(|err| TestCaseError::fail(format!("record_history failed: {err}")))?;

        // One second before hot expiry: nothing is swept.
        let before_hot = store
            .sweep(created_at.saturating_add(hot_ttl).saturating_sub(1))
            .map_err(|err| TestCaseError::fail(format!("before_hot sweep failed: {err}")))?;
        prop_assert!(before_hot.snapshots.is_empty());
        prop_assert_eq!(before_hot.history, 0);

        // At hot expiry: only hot snapshot + its pages are swept.
        let at_hot = store
            .sweep(created_at.saturating_add(hot_ttl))
            .map_err(|err| TestCaseError::fail(format!("at_hot sweep failed: {err}")))?;
        prop_assert_eq!(at_hot.snapshots, vec![hot_id]);
        let expected_hot_pages = u64::try_from(hot_pages)
            .map_err(|err| TestCaseError::fail(format!("page count overflow: {err}")))?;
        prop_assert_eq!(at_hot.pages, expected_hot_pages);
        prop_assert_eq!(at_hot.history, 0);
        prop_assert_eq!(store.history(&principal, "q-prop"), Ok(history));
        prop_assert!(store.snapshot(&principal, &comp_id).is_ok());

        // At history expiry: history is swept while comparison snapshot stays.
        let at_hist = store
            .sweep(created_at.saturating_add(history_ttl))
            .map_err(|err| TestCaseError::fail(format!("at_hist sweep failed: {err}")))?;
        prop_assert!(at_hist.snapshots.is_empty());
        prop_assert_eq!(at_hist.history, 1);
        prop_assert!(store.snapshot(&principal, &comp_id).is_ok());

        // At comparison expiry: comparison snapshot is swept and backend empties.
        let at_comp = store
            .sweep(created_at.saturating_add(comparison_ttl))
            .map_err(|err| TestCaseError::fail(format!("at_comp sweep failed: {err}")))?;
        prop_assert_eq!(at_comp.snapshots, vec![comp_id]);
        prop_assert!(store.backend().is_empty());
    }

    /// Backend quota limits, unavailability toggling, and record corruption
    /// surface as typed `StoreError` variants without panicking.
    #[test]
    fn prop_backend_quota_unavailable_and_corruption_faults(
        seed in any::<u8>(),
        created_at in 1u64..100_000,
        corrupt_bytes in prop::collection::vec(any::<u8>(), 0..=32),
        raw_candidates in arb_candidates(),
    ) {
        let policy = RetentionPolicy {
            hot_intermediate_ttl: 60,
            comparison_ttl: 3_600,
            history_ttl: 600,
        };
        let signer = signing_key(seed);
        let principal = user_principal("tenant-a");
        let spec = make_parent_spec(
            "tenant-a",
            "ranker-v1",
            created_at,
            20,
            2,
            RetentionClass::HotIntermediate,
            build_candidates(&raw_candidates),
        );
        let parent = RecommendationSnapshot::sign(spec, "ranker", &signer)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;

        // Capacity of 1 allows parent admission but rejects first page with QuotaExceeded.
        let mut bounded = RecommendationStore::open(MemoryBackend::with_max_records(1), policy);
        let id = bounded
            .admit_parent(&principal, parent.envelope.clone())
            .map_err(|err| TestCaseError::fail(format!("bounded admit_parent failed: {err}")))?;
        let first_page = parent
            .sign_page(parent.first_cursor(), "ranker", &signer)
            .map_err(|err| TestCaseError::fail(format!("sign_page failed: {err}")))?;
        prop_assert_eq!(
            bounded.admit_page(&principal, first_page.envelope),
            Err(StoreError::QuotaExceeded)
        );
        prop_assert!(bounded.snapshot(&principal, &id).is_ok());

        // Unavailable backend surfaces StoreError::Unavailable and recovers cleanly.
        bounded.backend_mut().set_unavailable(true);
        prop_assert_eq!(bounded.snapshot(&principal, &id), Err(StoreError::Unavailable));
        prop_assert_eq!(bounded.sweep(created_at.saturating_add(1_000)), Err(StoreError::Unavailable));
        bounded.backend_mut().set_unavailable(false);
        prop_assert!(bounded.snapshot(&principal, &id).is_ok());

        // Overwriting the stored snapshot record with arbitrary bytes yields StoreError::Corrupt.
        let snap_key = bounded
            .backend()
            .keys()
            .into_iter()
            .find(|key| key.contains("/s/"))
            .ok_or_else(|| TestCaseError::fail("expected snapshot key in backend"))?;
        bounded.backend_mut().overwrite(&snap_key, corrupt_bytes);
        let corrupt_read = bounded.snapshot(&principal, &id);
        prop_assert!(matches!(corrupt_read, Err(StoreError::Corrupt(_))));
    }
}
