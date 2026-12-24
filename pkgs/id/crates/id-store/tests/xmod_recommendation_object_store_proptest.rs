//! Cross-module property-based integration tests for `recommendation_object`
//! and `recommendation_store`.
//!
//! Validates:
//! - [`ranked`] cutoff exclusion (`arrival_sequence <= cutoff`), deterministic
//!   descending `score_micros` / ascending `id` tie-break order, and lossless
//!   page iteration via [`RecommendationSnapshot::sign_page`] and `next_cursor`.
//! - [`RecommendationStore`] parent + page admission, tenant isolation
//!   (`StoreError::Unauthorized`), idempotent `set_legal_hold`, and TTL `sweep`
//!   protection for held snapshots vs reclamation of expired unheld snapshots.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use ed25519_dalek::SigningKey;
use id_store::recommendation_object::{
    Candidate, ParentSpec, RecommendationSnapshot, RetentionClass, RetentionPolicy, ranked,
};
use id_store::recommendation_store::{
    IdempotencyKey, MemoryBackend, Principal, RecommendationStore, StoreError,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `ranked` must exclude candidates past `cutoff`, order by descending score
    /// then ascending ID, and signed page traversal must visit every ranked item
    /// exactly once.
    #[test]
    fn prop_ranked_cutoff_order_and_full_page_traversal(
        raw in prop::collection::vec((0u64..=100u64, 0u64..=20u64), 1..=15),
        cutoff in 0u64..=20u64,
        page_size in 1u64..=5u64,
    ) {
        let candidates: Vec<Candidate> = raw
            .into_iter()
            .enumerate()
            .map(|(idx, (score, arrival))| Candidate {
                id: format!("cand-{idx:02}"),
                score_micros: score,
                arrival_sequence: arrival,
            })
            .collect();

        let expected = ranked(&candidates, cutoff);
        for c in &expected {
            prop_assert!(c.arrival_sequence <= cutoff);
        }
        for pair in expected.windows(2) {
            let ord = pair[1]
                .score_micros
                .cmp(&pair[0].score_micros)
                .then_with(|| pair[0].id.cmp(&pair[1].id));
            prop_assert!(ord != std::cmp::Ordering::Greater);
        }

        let spec = ParentSpec {
            tenant: "tenant-a".to_owned(),
            subject: "user-1".to_owned(),
            input_ref: "hist-1".to_owned(),
            algorithm: "ranker-v1".to_owned(),
            model_version: "m1".to_owned(),
            created_at: 1_000,
            cutoff_sequence: cutoff,
            page_size,
            candidates,
            provenance: "test-run".to_owned(),
            retention: RetentionClass::HotIntermediate,
        };
        let key = signing_key(5);
        let snap = RecommendationSnapshot::sign(spec, "signer-1", &key).unwrap();

        let mut collected = Vec::new();
        let mut cursor = Some(snap.first_cursor());
        while let Some(cur) = cursor {
            let page = snap.sign_page(cur, "signer-1", &key).unwrap();
            collected.extend(page.content.entries.clone());
            cursor = page.next_cursor();
        }
        prop_assert_eq!(collected, expected);
    }

    /// `RecommendationStore` must enforce tenant isolation, honor idempotent legal
    /// holds during `sweep`, and reclaim unheld snapshots once past their TTL.
    #[test]
    fn prop_store_tenant_isolation_legal_hold_and_sweep(
        hold_snapshot in any::<bool>(),
        ttl in 10u64..=500u64,
        created_at in 100u64..=1000u64,
    ) {
        let policy = RetentionPolicy {
            hot_intermediate_ttl: ttl,
            comparison_ttl: ttl.saturating_mul(2),
            history_ttl: ttl,
        };
        let mut store = RecommendationStore::open(MemoryBackend::new(), policy);

        let admin_a = Principal {
            tenant: "tenant-a".to_owned(),
            id: "admin-1".to_owned(),
            admin: true,
        };
        let admin_b = Principal {
            tenant: "tenant-b".to_owned(),
            id: "admin-2".to_owned(),
            admin: true,
        };

        let key = signing_key(9);
        let spec = ParentSpec {
            tenant: "tenant-a".to_owned(),
            subject: "subj-1".to_owned(),
            input_ref: "hist-9".to_owned(),
            algorithm: "ranker-v1".to_owned(),
            model_version: "m1".to_owned(),
            created_at,
            cutoff_sequence: 10,
            page_size: 2,
            candidates: vec![Candidate {
                id: "c1".to_owned(),
                score_micros: 500,
                arrival_sequence: 1,
            }],
            provenance: "proptest".to_owned(),
            retention: RetentionClass::HotIntermediate,
        };
        let snap = RecommendationSnapshot::sign(spec, "signer-a", &key).unwrap();
        let page = snap.sign_page(snap.first_cursor(), "signer-a", &key).unwrap();

        // Cross-tenant admission must fail with Unauthorized.
        prop_assert_eq!(
            store.admit_parent(&admin_b, snap.envelope.clone()),
            Err(StoreError::Unauthorized)
        );

        let snap_id = store.admit_parent(&admin_a, snap.envelope).unwrap();
        let _page_id = store.admit_page(&admin_a, page.envelope).unwrap();

        if hold_snapshot {
            let idem = IdempotencyKey("hold-k1".to_owned());
            let gen1 = store.set_legal_hold(&admin_a, &idem, &snap_id, true, None).unwrap();
            let gen2 = store.set_legal_hold(&admin_a, &idem, &snap_id, true, None).unwrap();
            prop_assert_eq!(gen1, gen2);
        }

        let sweep_time = created_at.saturating_add(ttl).saturating_add(1);
        let _report = store.sweep(sweep_time).unwrap();

        let after = store.snapshot(&admin_a, &snap_id);
        if hold_snapshot {
            prop_assert!(after.is_ok());
        } else {
            prop_assert!(matches!(after, Err(StoreError::NotFound)));
        }
    }
}
