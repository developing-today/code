//! Pass-4 property-based audit tests for `id_store::recommendation_store`.
//!
//! Refs #10189, #9140.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::recommendation_store::{MemoryBackend, RECORD_SCHEMA, RecordBackend, StoreError};
use proptest::prelude::*;

fn key_strategy() -> impl Strategy<Value = String> {
    "[a-z]{1,6}/[a-z0-9]{1,8}"
}

#[test]
fn record_schema_and_error_display_are_non_empty() {
    assert_eq!(RECORD_SCHEMA, "id/recommendation-store-record/v1");
    for err in [
        StoreError::NotFound,
        StoreError::Unauthorized,
        StoreError::Stale,
        StoreError::Conflict,
        StoreError::QuotaExceeded,
        StoreError::Unavailable,
        StoreError::Corrupt("test"),
        StoreError::Retryable,
    ] {
        assert!(!err.to_string().is_empty());
    }
}

proptest! {
    #[test]
    fn memory_backend_conditional_put_delete_and_stale_checks(
        key in key_strategy(),
        v1 in proptest::collection::vec(any::<u8>(), 0..=128),
        v2 in proptest::collection::vec(any::<u8>(), 0..=128),
    ) {
        let mut backend = MemoryBackend::new();
        prop_assert!(backend.is_empty());
        prop_assert_eq!(backend.get(&key), Ok(None));

        // Conditional insert succeeds when absent; duplicate absent-insert is Stale.
        let g1 = backend.put(&key, None, v1.clone()).unwrap();
        prop_assert_eq!(backend.len(), 1);
        prop_assert_eq!(backend.put(&key, None, v2.clone()), Err(StoreError::Stale));

        let stored = backend.get(&key).unwrap().unwrap();
        prop_assert_eq!(stored.generation, g1);
        prop_assert_eq!(stored.bytes, v1);

        // Conditional update with wrong generation fails without mutating bytes.
        prop_assert_eq!(
            backend.put(&key, Some(g1.wrapping_add(1)), v2.clone()),
            Err(StoreError::Stale)
        );
        let g2 = backend.put(&key, Some(g1), v2.clone()).unwrap();
        prop_assert!(g2 > g1);
        prop_assert_eq!(backend.get(&key).unwrap().unwrap().bytes, v2);

        // Conditional delete requires exact generation.
        prop_assert_eq!(backend.delete(&key, g1), Err(StoreError::Stale));
        backend.delete(&key, g2).unwrap();
        prop_assert!(backend.is_empty());
        prop_assert_eq!(backend.delete(&key, g2), Err(StoreError::Stale));
    }

    #[test]
    fn memory_backend_transaction_rolls_back_on_error_and_commits_on_ok(
        k1 in key_strategy(),
        k2 in key_strategy(),
        b1 in proptest::collection::vec(any::<u8>(), 1..=64),
        b2 in proptest::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(k1 != k2);
        let mut backend = MemoryBackend::new();

        // Failing transaction leaves zero partial writes.
        let failed: Result<(), StoreError> = backend.transaction(|tx| {
            tx.put(&k1, None, b1.clone())?;
            Err(StoreError::Conflict)
        });
        prop_assert_eq!(failed, Err(StoreError::Conflict));
        prop_assert!(backend.is_empty());

        // Succeeding transaction commits all writes atomically.
        let (g1, g2) = backend
            .transaction(|tx| {
                let g1 = tx.put(&k1, None, b1.clone())?;
                let g2 = tx.put(&k2, None, b2.clone())?;
                Ok((g1, g2))
            })
            .unwrap();
        prop_assert!(g2 > g1);
        prop_assert_eq!(backend.len(), 2);
        prop_assert_eq!(backend.get(&k1).unwrap().unwrap().bytes, b1);
        prop_assert_eq!(backend.get(&k2).unwrap().unwrap().bytes, b2);
    }

    #[test]
    fn memory_backend_quota_and_unavailable_guards(
        cap in 1usize..=6usize,
        payload in proptest::collection::vec(any::<u8>(), 0..=32),
    ) {
        let mut backend = MemoryBackend::with_max_records(cap);
        let mut first_gen = 0u64;
        for i in 0..cap {
            let g = backend.put(&format!("k/{i}"), None, payload.clone()).unwrap();
            if i == 0 {
                first_gen = g;
            }
        }
        // New key past capacity fails with QuotaExceeded, but in-place update succeeds.
        prop_assert_eq!(
            backend.put(&format!("k/{cap}"), None, payload.clone()),
            Err(StoreError::QuotaExceeded)
        );
        prop_assert!(backend.put("k/0", Some(first_gen), payload.clone()).is_ok());

        // Unavailable fails every operation cleanly.
        backend.set_unavailable(true);
        prop_assert_eq!(backend.get("k/0"), Err(StoreError::Unavailable));
        prop_assert_eq!(backend.scan("k/"), Err(StoreError::Unavailable));
        prop_assert_eq!(backend.retention_window("k/", None), Err(StoreError::Unavailable));
        prop_assert_eq!(backend.put("k/x", None, payload), Err(StoreError::Unavailable));
        prop_assert_eq!(backend.delete("k/0", first_gen), Err(StoreError::Unavailable));
    }

    #[test]
    fn retention_window_is_strictly_ordered_and_rejects_bad_cursor(
        count in 1usize..=40usize,
    ) {
        let mut backend = MemoryBackend::new();
        for i in 0..count {
            backend
                .put(&format!("hist/v1/t1/{i:04}"), None, vec![u8::try_from(i).unwrap()])
                .unwrap();
        }
        // Bad cursor outside prefix is Corrupt.
        prop_assert_eq!(
            backend.retention_window("hist/v1/", Some("other/0000")),
            Err(StoreError::Corrupt("retention cursor"))
        );

        // Walk windows until empty; must visit every key in strictly ascending order.
        let mut visited = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let batch = backend
                .retention_window("hist/v1/", cursor.as_deref())
                .unwrap();
            if batch.is_empty() {
                break;
            }
            prop_assert!(batch.len() <= 32);
            for (k, _) in &batch {
                if let Some(prev) = visited.last() {
                    prop_assert!(k > prev);
                }
                visited.push(k.clone());
            }
            cursor = visited.last().cloned();
        }
        prop_assert_eq!(visited.len(), count);
    }
}
