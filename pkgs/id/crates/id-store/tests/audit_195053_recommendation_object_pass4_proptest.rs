//! Pass-4 property-based audit tests for `id_store::recommendation_object` (run 195053).
//!
//! Refs #9084, #9140, #10173.
//!
//! Validates:
//! - End-to-end signed `RecommendationSnapshot` + `RecommendationPage` cursor
//!   chain admission into `RecommendationObjects`, admission idempotence, exact
//!   page reconstruction of `ranked(&candidates, cutoff)`, and `page_count`.
//! - Cross-tenant `Unauthorized` isolation on snapshot, hold, comparison,
//!   deletion, and history operations.
//! - Legal hold (`LegalHold`) and active comparison (`Referenced`) protection
//!   against both explicit `delete` and TTL `sweep`, plus clean release and
//!   decoupled `HistoryRecord` retention.
//! - `ParentSpec::payload()` rejection of duplicate candidate IDs
//!   (`DuplicateCandidate`) and out-of-bounds `page_size` (`Malformed`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::recommendation_object::{
    Candidate, HistoryRecord, MAX_PAGE_SIZE, ParentSpec, RecommendationError,
    RecommendationObjects, RecommendationSnapshot, RetentionClass, RetentionPolicy, ranked,
};
use proptest::prelude::*;

fn arb_candidate() -> impl Strategy<Value = Candidate> {
    ("[a-z][a-z0-9_-]{0,12}", 0u64..100_000u64, 0u64..120u64).prop_map(
        |(id, score_micros, arrival_sequence)| Candidate {
            id,
            score_micros,
            arrival_sequence,
        },
    )
}

fn arb_unique_candidates(max_len: usize) -> impl Strategy<Value = Vec<Candidate>> {
    prop::collection::vec(arb_candidate(), 0..=max_len).prop_map(|cands| {
        let mut seen = BTreeSet::new();
        cands
            .into_iter()
            .filter(|c| seen.insert(c.id.clone()))
            .collect()
    })
}

fn make_spec(
    tenant: &str,
    subject: &str,
    created_at: u64,
    cutoff: u64,
    page_size: u64,
    candidates: Vec<Candidate>,
    retention: RetentionClass,
) -> ParentSpec {
    ParentSpec {
        tenant: tenant.to_owned(),
        subject: subject.to_owned(),
        input_ref: format!("history/{subject}"),
        algorithm: "rank-v1".to_owned(),
        model_version: "2026.12".to_owned(),
        created_at,
        cutoff_sequence: cutoff,
        page_size,
        candidates,
        provenance: "audit-195053".to_owned(),
        retention,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Signing a parent snapshot and walking its entire `first_cursor()` ->
    /// `sign_page()` -> `admit_page()` -> `next_cursor()` chain must reconstruct
    /// `ranked(&candidates, cutoff)` losslessly and remain idempotent on replay.
    #[test]
    fn prop_signed_snapshot_and_page_chain_reconstructs_ranked_list(
        candidates in arb_unique_candidates(25),
        cutoff in 0u64..120u64,
        page_size in 1u64..=8u64,
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let spec = make_spec(
            "tenant-alpha",
            "user-1",
            1_000,
            cutoff,
            page_size,
            candidates.clone(),
            RetentionClass::HotIntermediate,
        );
        let snap = RecommendationSnapshot::sign(spec, "signer-1", &key).unwrap();

        let policy = RetentionPolicy {
            hot_intermediate_ttl: 300,
            comparison_ttl: 3_600,
            history_ttl: 600,
        };
        let mut store = RecommendationObjects::new(policy);

        // Parent admission is idempotent.
        let id1 = store.admit_parent(snap.envelope.clone()).unwrap();
        let id2 = store.admit_parent(snap.envelope.clone()).unwrap();
        prop_assert_eq!(id1, snap.id);
        prop_assert_eq!(id2, snap.id);
        prop_assert_eq!(store.snapshot_count(), 1);

        let mut cursor = Some(snap.first_cursor());
        let mut reconstructed = Vec::new();
        let mut pages_admitted = 0usize;
        while let Some(cur) = cursor {
            let page = snap.sign_page(cur, "signer-1", &key).unwrap();
            let pid1 = store.admit_page(page.envelope.clone()).unwrap();
            let pid2 = store.admit_page(page.envelope.clone()).unwrap();
            prop_assert_eq!(pid1, pid2);

            let fetched = store.page("tenant-alpha", &snap.id, cur.position).unwrap();
            prop_assert_eq!(&fetched.content, &page.content);
            reconstructed.extend(fetched.content.entries.clone());
            pages_admitted += 1;
            cursor = page.next_cursor();
        }

        let expected = ranked(&candidates, cutoff);
        prop_assert_eq!(reconstructed, expected);
        prop_assert_eq!(store.page_count(&snap.id), pages_admitted);
    }

    /// Tenant isolation, legal holds, comparison references, and decoupled
    /// history TTLs must enforce their exact protection and sweep boundaries.
    #[test]
    fn prop_tenant_isolation_holds_comparisons_and_sweep(
        created_at in 100u64..10_000u64,
        hot_ttl in 10u64..500u64,
        cmp_extra in 10u64..500u64,
        hist_ttl in 10u64..500u64,
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let cmp_ttl = hot_ttl + cmp_extra;
        let policy = RetentionPolicy {
            hot_intermediate_ttl: hot_ttl,
            comparison_ttl: cmp_ttl,
            history_ttl: hist_ttl,
        };
        let mut store = RecommendationObjects::new(policy);

        let s_hot = RecommendationSnapshot::sign(
            make_spec("tenant-a", "subj-1", created_at, 10, 5, Vec::new(), RetentionClass::HotIntermediate),
            "signer-a",
            &key,
        )
        .unwrap();
        let s_cmp = RecommendationSnapshot::sign(
            make_spec("tenant-a", "subj-2", created_at, 10, 5, Vec::new(), RetentionClass::Comparison),
            "signer-a",
            &key,
        )
        .unwrap();

        let id_hot = store.admit_parent(s_hot.envelope).unwrap();
        let id_cmp = store.admit_parent(s_cmp.envelope).unwrap();

        // Cross-tenant access must fail with Unauthorized.
        prop_assert_eq!(
            store.snapshot("tenant-b", &id_hot).unwrap_err(),
            RecommendationError::Unauthorized
        );
        prop_assert_eq!(
            store.set_legal_hold("tenant-b", &id_hot, true).unwrap_err(),
            RecommendationError::Unauthorized
        );
        prop_assert_eq!(
            store.delete("tenant-b", &id_hot).unwrap_err(),
            RecommendationError::Unauthorized
        );

        // Record decoupled history for tenant-a.
        store.record_history(
            "hist-1",
            HistoryRecord {
                tenant: "tenant-a".to_owned(),
                input_ref: "history/subj-1".to_owned(),
                created_at,
            },
        );
        prop_assert_eq!(
            store.history("tenant-b", "hist-1").unwrap_err(),
            RecommendationError::Unauthorized
        );

        // Place legal hold on s_hot and comparison between s_hot and s_cmp.
        store.set_legal_hold("tenant-a", &id_hot, true).unwrap();
        let comp = store.compare("tenant-a", &id_hot, &id_cmp).unwrap();

        prop_assert_eq!(
            store.delete("tenant-a", &id_hot).unwrap_err(),
            RecommendationError::LegalHold
        );
        prop_assert_eq!(
            store.delete("tenant-a", &id_cmp).unwrap_err(),
            RecommendationError::Referenced
        );

        // Sweep well past both TTLs: neither snapshot is removed while held/referenced.
        let far_future = created_at + cmp_ttl + hist_ttl + 100;
        let sw1 = store.sweep(far_future);
        prop_assert!(sw1.snapshots.is_empty());
        prop_assert_eq!(sw1.history, 1);
        prop_assert_eq!(store.snapshot_count(), 2);

        // Release comparison (second release returns false) and lift legal hold.
        prop_assert!(store.release_comparison(&comp));
        prop_assert!(!store.release_comparison(&comp));
        store.set_legal_hold("tenant-a", &id_hot, false).unwrap();

        // Now sweep removes both expired snapshots cleanly.
        let sw2 = store.sweep(far_future);
        prop_assert_eq!(sw2.snapshots.len(), 2);
        prop_assert_eq!(store.snapshot_count(), 0);
    }

    /// `ParentSpec::payload()` must reject duplicate candidate IDs with
    /// `DuplicateCandidate` and out-of-bounds `page_size` (`0` or
    /// `> MAX_PAGE_SIZE`) with `Malformed`.
    #[test]
    fn prop_parent_spec_rejects_duplicates_and_invalid_page_size(
        dup_id in "[a-z][a-z0-9_-]{1,10}",
        s1 in 0u64..1000u64,
        s2 in 0u64..1000u64,
        extra_page in 1u64..=100u64,
    ) {
        let dup_spec = make_spec(
            "tenant-a",
            "subj-dup",
            500,
            10,
            5,
            vec![
                Candidate { id: dup_id.clone(), score_micros: s1, arrival_sequence: 1 },
                Candidate { id: dup_id, score_micros: s2, arrival_sequence: 2 },
            ],
            RetentionClass::HotIntermediate,
        );
        prop_assert_eq!(
            dup_spec.payload().unwrap_err(),
            RecommendationError::DuplicateCandidate
        );

        let zero_page = make_spec(
            "tenant-a",
            "subj-zero",
            500,
            10,
            0,
            Vec::new(),
            RetentionClass::HotIntermediate,
        );
        prop_assert!(matches!(
            zero_page.payload(),
            Err(RecommendationError::Malformed(_))
        ));

        let over_page = make_spec(
            "tenant-a",
            "subj-over",
            500,
            10,
            MAX_PAGE_SIZE + extra_page,
            Vec::new(),
            RetentionClass::HotIntermediate,
        );
        prop_assert!(matches!(
            over_page.payload(),
            Err(RecommendationError::Malformed(_))
        ));
    }
}
