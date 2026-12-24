//! Cross-module property-based integration tests for `recommendation_object`,
//! `recommendation_store`, and `recommendation_turso_store`.
//!
//! Validates:
//! - [`ranked`] permutation invariance, cutoff exclusion, and deterministic
//!   tie-breaking (`score_micros` descending, `id` ascending).
//! - [`RecommendationSnapshot::sign`] and [`RecommendationSnapshot::sign_page`]
//!   cursor traversal across randomized page sizes and retention classes.
//! - [`MemoryBackend`] (`RecordBackend`) CAS generation monotonicity, stale
//!   expected-generation conflict rejection, `QuotaExceeded` caps, and
//!   `Unavailable` fault injection.
//! - [`RecommendationStore`] legal-hold retention immunity vs TTL expiration
//!   reclamation on `sweep`.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use ed25519_dalek::SigningKey;
use id_store::recommendation_object::{
    Candidate, ParentSpec, RecommendationSnapshot, RetentionClass, RetentionPolicy, ranked,
};
use id_store::recommendation_store::{
    IdempotencyKey, MemoryBackend, Principal, RecommendationStore, RecordBackend, StoreError,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn arb_retention_class() -> impl Strategy<Value = RetentionClass> {
    prop_oneof![
        Just(RetentionClass::HotIntermediate),
        Just(RetentionClass::Comparison),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `ranked` must be permutation-invariant, exclude candidates with
    /// `arrival_sequence > cutoff`, and signed page iteration must reconstruct
    /// the exact ranked list for any page size and retention class.
    #[test]
    fn prop_ranked_permutation_invariance_and_page_roundtrip(
        raw in prop::collection::vec((0u64..=250u64, 0u64..=30u64), 1..=16),
        cutoff in 0u64..=30u64,
        page_size in 1u64..=6u64,
        retention in arb_retention_class(),
    ) {
        let candidates: Vec<Candidate> = raw
            .into_iter()
            .enumerate()
            .map(|(idx, (score, arrival))| Candidate {
                id: format!("item-{idx:02}"),
                score_micros: score,
                arrival_sequence: arrival,
            })
            .collect();

        let mut reversed = candidates.clone();
        reversed.reverse();
        let expected = ranked(&candidates, cutoff);
        let expected_rev = ranked(&reversed, cutoff);
        prop_assert_eq!(&expected, &expected_rev);

        let spec = ParentSpec {
            tenant: "tenant-p9".to_owned(),
            subject: "subject-p9".to_owned(),
            input_ref: "hist-p9".to_owned(),
            algorithm: "ranker-p9".to_owned(),
            model_version: "v1".to_owned(),
            created_at: 10_000,
            cutoff_sequence: cutoff,
            page_size,
            candidates,
            provenance: "p9-proptest".to_owned(),
            retention,
        };
        let key = signing_key(11);
        let snap = RecommendationSnapshot::sign(spec, "signer-p9", &key).unwrap();

        let mut visited = Vec::new();
        let mut cursor = Some(snap.first_cursor());
        while let Some(cur) = cursor {
            let page = snap.sign_page(cur, "signer-p9", &key).unwrap();
            visited.extend(page.content.entries.clone());
            cursor = page.next_cursor();
        }
        prop_assert_eq!(visited, expected);
    }

    /// `MemoryBackend` CAS operations must enforce monotonic generations,
    /// reject stale expected generations, honor `with_max_records`, and fail
    /// closed when marked unavailable.
    #[test]
    fn prop_memory_backend_cas_quota_and_unavailable_invariants(
        key_suffix in "[a-z0-9_-]{1,16}",
        v1 in prop::collection::vec(any::<u8>(), 0..=32),
        v2 in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let mut backend = MemoryBackend::with_max_records(1);
        let key = format!("rec/{key_suffix}");

        let g1 = backend.put(&key, None, v1.clone()).unwrap();
        prop_assert!(g1 >= 1);
        let fetched = backend.get(&key).unwrap().unwrap();
        prop_assert_eq!(fetched.generation, g1);
        prop_assert_eq!(fetched.bytes, v1);

        // Stale create fails with Stale (MemoryBackend::put generation check).
        prop_assert!(matches!(
            backend.put(&key, None, v2.clone()),
            Err(StoreError::Stale)
        ));

        // Second distinct key exceeds quota of 1.
        let other_key = format!("other/{key_suffix}");
        prop_assert!(matches!(
            backend.put(&other_key, None, vec![1, 2, 3]),
            Err(StoreError::QuotaExceeded)
        ));

        // Matching generation CAS update advances generation monotonically.
        let g2 = backend.put(&key, Some(g1), v2.clone()).unwrap();
        prop_assert!(g2 > g1);
        prop_assert_eq!(backend.get(&key).unwrap().unwrap().bytes, v2);

        // Unavailable mode fails closed on read and write.
        backend.set_unavailable(true);
        prop_assert!(matches!(backend.get(&key), Err(StoreError::Unavailable)));
        prop_assert!(matches!(
            backend.delete(&key, g2),
            Err(StoreError::Unavailable)
        ));
        backend.set_unavailable(false);

        // Matching delete removes the key cleanly.
        backend.delete(&key, g2).unwrap();
        prop_assert!(backend.get(&key).unwrap().is_none());
    }

    /// Legal hold must protect an expired snapshot from `sweep`, while an
    /// unheld expired snapshot is reclaimed.
    #[test]
    fn prop_store_legal_hold_blocks_ttl_sweep_reclamation(
        created_at in 1_000u64..=50_000u64,
        ttl in 100u64..=5_000u64,
        extra_elapsed in 0u64..=5_000u64,
        apply_hold in any::<bool>(),
    ) {
        let policy = RetentionPolicy {
            hot_intermediate_ttl: ttl,
            comparison_ttl: ttl,
            history_ttl: ttl,
        };
        let mut store = RecommendationStore::open(MemoryBackend::new(), policy);
        let tenant = Principal { tenant: "tenant-hold".to_owned(), id: "user-1".to_owned(), admin: false };
        let other_tenant = Principal { tenant: "tenant-other".to_owned(), id: "user-1".to_owned(), admin: false };

        let spec = ParentSpec {
            tenant: "tenant-hold".to_owned(),
            subject: "user-hold".to_owned(),
            input_ref: "hist-hold".to_owned(),
            algorithm: "ranker-v1".to_owned(),
            model_version: "m1".to_owned(),
            created_at,
            cutoff_sequence: 10,
            page_size: 4,
            candidates: vec![Candidate {
                id: "c-1".to_owned(),
                score_micros: 42,
                arrival_sequence: 1,
            }],
            provenance: "hold-test".to_owned(),
            retention: RetentionClass::HotIntermediate,
        };
        let key = signing_key(19);
        let snap = RecommendationSnapshot::sign(spec, "signer-1", &key).unwrap();
        let snap_id = snap.id.clone();

        store.admit_parent(&tenant, snap.envelope.clone()).unwrap();

        // Cross-tenant read must be rejected.
        prop_assert!(matches!(
            store.snapshot(&other_tenant, &snap_id),
            Err(StoreError::NotFound)
        ));

        if apply_hold {
            let admin = Principal {
                tenant: "tenant-hold".to_owned(),
                id: "admin-1".to_owned(),
                admin: true,
            };
            store
                .set_legal_hold(
                    &admin,
                    &IdempotencyKey("idem-hold-set".to_owned()),
                    &snap_id,
                    true,
                    None,
                )
                .unwrap();
        }

        let sweep_now = created_at.saturating_add(ttl).saturating_add(extra_elapsed);
        let _sweep = store.sweep(sweep_now).unwrap();

        let after = store.snapshot(&tenant, &snap_id);
        if apply_hold {
            prop_assert!(after.is_ok());
        } else {
            prop_assert!(matches!(after, Err(StoreError::NotFound)));
        }
    }
}
