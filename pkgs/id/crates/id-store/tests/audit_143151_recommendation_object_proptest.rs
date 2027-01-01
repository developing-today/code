//! Property-based tests for `id_store::recommendation_object`
//! (issues #10173, #9084, #9140).
//!
//! Complements the unit `proptests` inside `src/recommendation_object.rs`
//! (which test `ranked`, `page_at`, and `RetentionClass`/`RetentionPolicy`)
//! by exercising signed parent/page envelope verification, domain separation,
//! cursor-chain pagination, tenant isolation, page immutability conflicts,
//! `#9084` legal-hold and comparison reference fences, cascade deletion,
//! history isolation, and `sweep` TTL boundaries.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use proptest::prelude::*;

use id_core::hash_profile::ProfileDispatch;
use id_store::recommendation_object::{
    Candidate, Cursor, HistoryRecord, MAX_PAGE_SIZE, ParentSpec, RecommendationError,
    RecommendationObjects, RecommendationSnapshot, RetentionClass, RetentionPolicy,
};

fn unique_candidates_strategy() -> impl Strategy<Value = Vec<Candidate>> {
    prop::collection::vec(("[a-z0-9_-]{1,12}", 0_u64..10_000_u64, 0_u64..50_u64), 0..=20).prop_map(
        |raw| {
            let mut seen = BTreeSet::new();
            raw.into_iter()
                .filter_map(|(id, score_micros, arrival_sequence)| {
                    seen.insert(id.clone()).then_some(Candidate {
                        id,
                        score_micros,
                        arrival_sequence,
                    })
                })
                .collect()
        },
    )
}

fn retention_class_strategy() -> impl Strategy<Value = RetentionClass> {
    prop_oneof![
        Just(RetentionClass::HotIntermediate),
        Just(RetentionClass::Comparison),
    ]
}

fn make_spec(
    tenant: String,
    created_at: u64,
    cutoff_sequence: u64,
    page_size: u64,
    candidates: Vec<Candidate>,
    retention: RetentionClass,
) -> ParentSpec {
    ParentSpec {
        tenant,
        subject: "subject-1".to_owned(),
        input_ref: "history:in-1".to_owned(),
        algorithm: "score-desc-id-asc-v1".to_owned(),
        model_version: "ranker-v1".to_owned(),
        created_at,
        cutoff_sequence,
        page_size,
        candidates,
        provenance: "ranker@audit".to_owned(),
        retention,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn parent_spec_rejects_empty_tenant_bad_page_size_and_duplicate_ids(
        candidates in unique_candidates_strategy(),
        bad_page_over in 1_u64..=10_000_u64,
        retention in retention_class_strategy(),
    ) {
        let empty_tenant = make_spec(
            String::new(),
            100,
            25,
            2,
            candidates.clone(),
            retention,
        );
        prop_assert!(matches!(
            empty_tenant.payload(),
            Err(RecommendationError::Malformed(_))
        ));

        let zero_page = make_spec(
            "tenant-a".to_owned(),
            100,
            25,
            0,
            candidates.clone(),
            retention,
        );
        prop_assert!(matches!(
            zero_page.payload(),
            Err(RecommendationError::Malformed(_))
        ));

        let over_page = make_spec(
            "tenant-a".to_owned(),
            100,
            25,
            MAX_PAGE_SIZE.saturating_add(bad_page_over),
            candidates.clone(),
            retention,
        );
        prop_assert!(matches!(
            over_page.payload(),
            Err(RecommendationError::Malformed(_))
        ));

        if let Some(first) = candidates.first().cloned() {
            let mut dup_list = candidates;
            dup_list.push(first);
            let dup_spec = make_spec("tenant-a".to_owned(), 100, 25, 2, dup_list, retention);
            prop_assert_eq!(dup_spec.payload(), Err(RecommendationError::DuplicateCandidate));
        }
    }

    #[test]
    fn signed_parent_and_page_chain_round_trips_and_enforces_domain_and_parent_binding(
        tenant in "[a-z0-9-]{1,12}",
        candidates in unique_candidates_strategy(),
        cutoff in 0_u64..=50_u64,
        page_size in 1_u64..=6_u64,
        retention in retention_class_strategy(),
        key_a_byte in any::<u8>(),
        key_b_byte in any::<u8>(),
    ) {
        prop_assume!(key_a_byte != key_b_byte);
        let key_a = SigningKey::from_bytes(&[key_a_byte; 32]);
        let key_b = SigningKey::from_bytes(&[key_b_byte; 32]);
        let dispatch = ProfileDispatch::default();

        let spec_a = make_spec(tenant.clone(), 1_000, cutoff, page_size, candidates.clone(), retention);
        let spec_b = make_spec(tenant, 1_001, cutoff, page_size, candidates, retention);

        let snap_a = RecommendationSnapshot::sign(spec_a, "signer-a", &key_a).unwrap();
        let snap_b = RecommendationSnapshot::sign(spec_b, "signer-b", &key_b).unwrap();
        prop_assert_ne!(snap_a.id, snap_b.id);

        // Parent envelope verifies back to identical SnapshotId and ParentSpec.
        let verified_parent =
            RecommendationSnapshot::verify(snap_a.envelope.clone(), &dispatch).unwrap();
        prop_assert_eq!(verified_parent.id, snap_a.id);
        prop_assert_eq!(verified_parent.spec, snap_a.spec.clone());

        // Signing a page with another parent's cursor is refused.
        prop_assert_eq!(
            snap_a.sign_page(snap_b.first_cursor(), "signer-a", &key_a),
            Err(RecommendationError::WrongParentSnapshotId)
        );

        // Walk the full cursor chain and verify each signed page.
        let mut cursor = Some(snap_a.first_cursor());
        let mut pages_seen = 0_usize;
        while let Some(cur) = cursor {
            let page = snap_a.sign_page(cur, "signer-a", &key_a).unwrap();
            prop_assert_ne!(page.envelope_id, snap_a.id);
            prop_assert_eq!(page.parent, snap_a.id);

            let verified_page = snap_a.verify_page(page.envelope.clone(), &dispatch).unwrap();
            prop_assert_eq!(verified_page.envelope_id, page.envelope_id);
            prop_assert_eq!(verified_page.content, page.content.clone());

            // Domain separation: page envelope rejected as parent, parent rejected as page.
            prop_assert_eq!(
                RecommendationSnapshot::verify(page.envelope.clone(), &dispatch),
                Err(RecommendationError::WrongDomain)
            );
            prop_assert_eq!(
                snap_a.verify_page(snap_a.envelope.clone(), &dispatch),
                Err(RecommendationError::WrongDomain)
            );

            // Cross-parent binding: page of snap_a rejected by snap_b.
            prop_assert_eq!(
                snap_b.verify_page(page.envelope.clone(), &dispatch),
                Err(RecommendationError::WrongParentSnapshotId)
            );

            pages_seen += 1;
            cursor = page.next_cursor();
        }
        prop_assert!(pages_seen >= 1);
    }

    #[test]
    fn store_enforces_tenant_isolation_page_immutability_reference_fence_and_sweep(
        tenant_a in "t-a-[a-z0-9]{1,6}",
        tenant_b in "t-b-[a-z0-9]{1,6}",
        candidates in unique_candidates_strategy(),
        created_at in 1_000_u64..100_000_u64,
        hot_ttl in 10_u64..500_u64,
        comp_ttl in 500_u64..2_000_u64,
        hist_ttl in 10_u64..500_u64,
        key_a_byte in 1_u8..=120_u8,
        key_b_byte in 121_u8..=250_u8,
    ) {
        let policy = RetentionPolicy {
            hot_intermediate_ttl: hot_ttl,
            comparison_ttl: comp_ttl,
            history_ttl: hist_ttl,
        };
        let mut store = RecommendationObjects::new(policy);
        let key_a = SigningKey::from_bytes(&[key_a_byte; 32]);
        let key_b = SigningKey::from_bytes(&[key_b_byte; 32]);

        let spec_hot = make_spec(
            tenant_a.clone(),
            created_at,
            50,
            3,
            candidates.clone(),
            RetentionClass::HotIntermediate,
        );
        let spec_comp = make_spec(
            tenant_a.clone(),
            created_at,
            50,
            3,
            candidates,
            RetentionClass::Comparison,
        );

        let snap_hot = RecommendationSnapshot::sign(spec_hot, "signer-a", &key_a).unwrap();
        let snap_comp = RecommendationSnapshot::sign(spec_comp, "signer-a", &key_a).unwrap();

        // Idempotent parent admission.
        let id_hot = store.admit_parent(snap_hot.envelope.clone()).unwrap();
        let id_hot_again = store.admit_parent(snap_hot.envelope.clone()).unwrap();
        prop_assert_eq!(id_hot, id_hot_again);
        let id_comp = store.admit_parent(snap_comp.envelope.clone()).unwrap();
        prop_assert_eq!(store.snapshot_count(), 2);

        // Tenant isolation on snapshot, page, hold, compare, delete, and history.
        prop_assert_eq!(
            store.snapshot(&tenant_b, &id_hot),
            Err(RecommendationError::Unauthorized)
        );
        prop_assert_eq!(
            store.page(&tenant_b, snap_hot.first_cursor()),
            Err(RecommendationError::Unauthorized)
        );
        prop_assert_eq!(
            store.set_legal_hold(&tenant_b, &id_hot, true),
            Err(RecommendationError::Unauthorized)
        );
        prop_assert_eq!(
            store.compare(&tenant_b, &id_hot, &id_comp),
            Err(RecommendationError::Unauthorized)
        );
        prop_assert_eq!(
            store.delete(&tenant_b, &id_hot),
            Err(RecommendationError::Unauthorized)
        );

        // Unadmitted valid page returns Ok(None); admitting same page is idempotent;
        // admitting a differently signed envelope for the same position yields Conflict.
        prop_assert_eq!(store.page(&tenant_a, snap_hot.first_cursor()).unwrap(), None);
        let page0_a = snap_hot.sign_page(snap_hot.first_cursor(), "signer-a", &key_a).unwrap();
        let page0_b = snap_hot.sign_page(snap_hot.first_cursor(), "signer-b", &key_b).unwrap();
        prop_assert_ne!(page0_a.envelope_id, page0_b.envelope_id);

        let admitted_id = store.admit_page(page0_a.envelope.clone()).unwrap();
        prop_assert_eq!(admitted_id, page0_a.envelope_id);
        prop_assert_eq!(store.admit_page(page0_a.envelope.clone()).unwrap(), admitted_id);
        prop_assert_eq!(
            store.admit_page(page0_b.envelope),
            Err(RecommendationError::Conflict)
        );
        prop_assert_eq!(store.page_count(&id_hot), 1);

        // History isolation: recording & deleting history never removes snapshots.
        store.record_history(
            "hist-1",
            HistoryRecord {
                tenant: tenant_a.clone(),
                input_ref: "history:in-1".to_owned(),
                created_at,
            },
        );
        prop_assert_eq!(
            store.history(&tenant_b, "hist-1"),
            Err(RecommendationError::Unauthorized)
        );
        prop_assert_eq!(
            store.delete_history(&tenant_b, "hist-1"),
            Err(RecommendationError::Unauthorized)
        );

        // Legal hold blocks both delete and sweep.
        store.set_legal_hold(&tenant_a, &id_hot, true).unwrap();
        prop_assert_eq!(
            store.delete(&tenant_a, &id_hot),
            Err(RecommendationError::LegalHold)
        );

        // Comparison reference fence blocks delete and sweep for both snapshots.
        let cmp = store.compare(&tenant_a, &id_hot, &id_comp).unwrap();
        store.set_legal_hold(&tenant_a, &id_hot, false).unwrap();
        prop_assert_eq!(
            store.delete(&tenant_a, &id_hot),
            Err(RecommendationError::Referenced)
        );
        prop_assert_eq!(
            store.delete(&tenant_a, &id_comp),
            Err(RecommendationError::Referenced)
        );

        // Sweep past both TTLs while comparison stands removes neither snapshot,
        // but does expire history past hist_ttl.
        let after_all_ttls = created_at
            .saturating_add(comp_ttl)
            .saturating_add(hot_ttl)
            .saturating_add(hist_ttl);
        let sweep_held = store.sweep(after_all_ttls);
        prop_assert!(sweep_held.snapshots.is_empty());
        prop_assert_eq!(sweep_held.pages, 0);
        prop_assert_eq!(sweep_held.history, 1);
        prop_assert_eq!(store.snapshot_count(), 2);

        // Releasing comparison returns true once, then false; sweep now cascades
        // both expired snapshots and removes id_hot's admitted page.
        prop_assert!(store.release_comparison(&cmp));
        prop_assert!(!store.release_comparison(&cmp));
        let sweep_after = store.sweep(after_all_ttls);
        prop_assert_eq!(sweep_after.snapshots.len(), 2);
        prop_assert_eq!(sweep_after.pages, 1);
        prop_assert_eq!(store.snapshot_count(), 0);
        prop_assert_eq!(store.page_count(&id_hot), 0);

        // Cursor against a removed snapshot returns WrongParentSnapshotId.
        prop_assert_eq!(
            store.page(
                &tenant_a,
                Cursor {
                    parent: id_hot,
                    position: 0,
                },
            ),
            Err(RecommendationError::WrongParentSnapshotId)
        );
    }
}
