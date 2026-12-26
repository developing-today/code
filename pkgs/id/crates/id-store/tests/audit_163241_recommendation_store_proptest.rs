#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for [`id_store::recommendation_store`]:
//! `MemoryBackend` optimistic concurrency / quota / unavailability semantics,
//! tenant-isolated history record persistence, and `sweep()` TTL expiration.
//!
//! Producer batch `163241` (Refs #9140, #10189, #4405, #20785).

use id_store::recommendation_object::{HistoryRecord, RetentionPolicy};
use id_store::recommendation_store::{
    MemoryBackend, Principal, RECORD_SCHEMA, RecommendationStore, RecordBackend, StoreError,
};
use proptest::prelude::*;

fn ascii_ident(min_len: usize, max_len: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', min_len..=max_len)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn memory_backend_enforces_optimistic_concurrency_quota_and_unavailable(
        key in ascii_ident(1, 24),
        v1 in prop::collection::vec(any::<u8>(), 1..64),
        v2 in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assert_eq!(RECORD_SCHEMA, "id/recommendation-store-record/v1");
        let mut backend = MemoryBackend::with_max_records(1);
        prop_assert!(backend.is_empty());

        // Inserting with wrong expected generation fails Stale.
        prop_assert_eq!(
            backend.put(&key, Some(1), v1.clone()).unwrap_err(),
            StoreError::Stale
        );

        let gen1 = backend.put(&key, None, v1.clone()).unwrap();
        prop_assert_eq!(backend.len(), 1);
        prop_assert_eq!(backend.get(&key).unwrap().unwrap().bytes, v1);

        // Second distinct key hits QuotaExceeded.
        let other_key = format!("{key}_other");
        prop_assert_eq!(
            backend.put(&other_key, None, v2.clone()).unwrap_err(),
            StoreError::QuotaExceeded
        );

        // Updating existing key with matching generation succeeds.
        let gen2 = backend.put(&key, Some(gen1), v2.clone()).unwrap();
        prop_assert!(gen2 > gen1);
        prop_assert_eq!(backend.get(&key).unwrap().unwrap().bytes, v2);

        // Unavailable mode fails reads/writes cleanly.
        backend.set_unavailable(true);
        prop_assert_eq!(backend.get(&key).unwrap_err(), StoreError::Unavailable);
        backend.set_unavailable(false);

        // Delete with stale generation fails; delete with current generation succeeds.
        prop_assert_eq!(backend.delete(&key, gen1).unwrap_err(), StoreError::Stale);
        backend.delete(&key, gen2).unwrap();
        prop_assert!(backend.is_empty());
    }

    #[test]
    fn history_records_are_tenant_isolated_and_idempotent(
        tenant_a in ascii_ident(1, 12),
        tenant_b_suffix in ascii_ident(1, 12),
        user_id in ascii_ident(1, 12),
        hist_id in ascii_ident(1, 16),
        input_ref in ascii_ident(1, 24),
        created_at in 1_u64..1_000_000_u64,
    ) {
        let tenant_b = format!("{tenant_a}_{tenant_b_suffix}");
        let principal_a = Principal {
            tenant: tenant_a.clone(),
            id: user_id.clone(),
            admin: false,
        };
        let principal_b = Principal {
            tenant: tenant_b,
            id: user_id,
            admin: false,
        };
        let policy = RetentionPolicy {
            hot_intermediate_ttl: 100,
            comparison_ttl: 200,
            history_ttl: 300,
        };
        let mut store = RecommendationStore::open(MemoryBackend::new(), policy);

        let rec = HistoryRecord {
            tenant: tenant_a,
            input_ref: input_ref.clone(),
            created_at,
        };

        // Cross-tenant write is rejected.
        prop_assert_eq!(
            store.record_history(&principal_b, &hist_id, &rec).unwrap_err(),
            StoreError::Unauthorized
        );

        // Same-tenant write succeeds and is idempotent on identical replay.
        store.record_history(&principal_a, &hist_id, &rec).unwrap();
        store.record_history(&principal_a, &hist_id, &rec).unwrap();

        // Owner tenant reads back exact record; other tenant gets NotFound.
        prop_assert_eq!(store.history(&principal_a, &hist_id).unwrap(), rec.clone());
        prop_assert_eq!(
            store.history(&principal_b, &hist_id).unwrap_err(),
            StoreError::NotFound
        );

        // Different payload under same ID conflicts.
        let different = HistoryRecord {
            input_ref: format!("{input_ref}_changed"),
            ..rec
        };
        prop_assert_eq!(
            store.record_history(&principal_a, &hist_id, &different).unwrap_err(),
            StoreError::Conflict
        );
    }

    #[test]
    fn sweep_expires_history_at_or_after_ttl_boundary(
        tenant in ascii_ident(1, 12),
        hist_id in ascii_ident(1, 16),
        created_at in 10_u64..50_000_u64,
        ttl in 1_u64..10_000_u64,
    ) {
        let principal = Principal {
            tenant: tenant.clone(),
            id: "u1".to_owned(),
            admin: false,
        };
        let policy = RetentionPolicy {
            hot_intermediate_ttl: 100,
            comparison_ttl: 200,
            history_ttl: ttl,
        };
        let mut store = RecommendationStore::open(MemoryBackend::new(), policy);
        let rec = HistoryRecord {
            tenant,
            input_ref: "query-1".to_owned(),
            created_at,
        };
        store.record_history(&principal, &hist_id, &rec).unwrap();

        // One tick before expiry: nothing swept.
        let before_sweep = store.sweep(created_at + ttl - 1).unwrap();
        prop_assert_eq!(before_sweep.history, 0);
        prop_assert_eq!(store.history(&principal, &hist_id).unwrap(), rec);

        // At exact expiry boundary: record is swept.
        let at_sweep = store.sweep(created_at + ttl).unwrap();
        prop_assert_eq!(at_sweep.history, 1);
        prop_assert_eq!(
            store.history(&principal, &hist_id).unwrap_err(),
            StoreError::NotFound
        );
    }
}
