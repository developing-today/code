//! Property-based tests for `id_store::recommendation_store` (audit batch 2027-01-01T17:47:38Z).
//!
//! Covers:
//! - `MemoryBackend` CRUD, strict generation monotonicity, and CAS (`StoreError::Stale`) invariants
//! - `MemoryBackend::with_max_records` quota enforcement on inserts vs. in-place updates
//! - `MemoryBackend::transaction` rollback atomicity on closure error
//! - `MemoryBackend::set_unavailable` uniform `StoreError::Unavailable` gating
//! - `MemoryBackend::overwrite` fault injection advancing generation without CAS check
//! - `MemoryBackend::scan` prefix isolation and sorted key order
//! - `MemoryBackend::retention_window` cursor validation (`StoreError::Corrupt("retention cursor")`)
//! - `StoreError` Display formatting, `From<RecommendationError>` mapping, and `RECORD_SCHEMA` anchor

use id_store::recommendation_object::RecommendationError;
use id_store::recommendation_store::{
    HoldState, IdempotencyKey, MemoryBackend, RECORD_SCHEMA, RecordBackend, STORE_ID_PROFILE,
    StoreError, Versioned,
};
use proptest::prelude::*;

fn key_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9/_-]{1,24}"
}

fn prefix_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_]{1,8}/"
}

fn bytes_strategy() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=64)
}

proptest! {
    #[test]
    fn memory_backend_put_get_delete_and_monotonic_generations(
        key in key_strategy(),
        first_bytes in bytes_strategy(),
        second_bytes in bytes_strategy(),
    ) {
        let mut backend = MemoryBackend::new();
        prop_assert!(backend.is_empty());
        prop_assert_eq!(backend.len(), 0);
        prop_assert_eq!(backend.get(&key), Ok(None));

        // Insert with stale expected generation must fail.
        prop_assert_eq!(
            backend.put(&key, Some(1), first_bytes.clone()),
            Err(StoreError::Stale)
        );
        prop_assert!(backend.is_empty());

        let g1 = backend
            .put(&key, None, first_bytes.clone())
            .map_err(|e| TestCaseError::fail(format!("initial put failed: {e}")))?;
        prop_assert!(g1 >= 1);
        prop_assert_eq!(backend.len(), 1);
        prop_assert!(!backend.is_empty());
        prop_assert_eq!(backend.keys(), vec![key.clone()]);
        prop_assert_eq!(
            backend.get(&key),
            Ok(Some(Versioned {
                generation: g1,
                bytes: first_bytes,
            }))
        );

        // Duplicate None-expected insert or wrong expected generation must fail with Stale.
        prop_assert_eq!(
            backend.put(&key, None, second_bytes.clone()),
            Err(StoreError::Stale)
        );
        prop_assert_eq!(
            backend.put(&key, Some(g1.saturating_add(1)), second_bytes.clone()),
            Err(StoreError::Stale)
        );

        let g2 = backend
            .put(&key, Some(g1), second_bytes.clone())
            .map_err(|e| TestCaseError::fail(format!("update put failed: {e}")))?;
        prop_assert!(g2 > g1);
        prop_assert_eq!(backend.len(), 1);
        prop_assert_eq!(
            backend.get(&key),
            Ok(Some(Versioned {
                generation: g2,
                bytes: second_bytes,
            }))
        );

        // Delete with wrong generation fails; delete with current generation succeeds.
        prop_assert_eq!(backend.delete(&key, g1), Err(StoreError::Stale));
        prop_assert_eq!(backend.delete(&key, g2), Ok(()));
        prop_assert!(backend.is_empty());
        prop_assert_eq!(backend.get(&key), Ok(None));
        prop_assert_eq!(backend.delete(&key, g2), Err(StoreError::Stale));
    }

    #[test]
    fn memory_backend_quota_caps_new_keys_but_allows_updates(
        max_records in 1usize..=5usize,
        raw_keys in prop::collection::btree_set(key_strategy(), 1..=8usize),
        payload in bytes_strategy(),
        update_payload in bytes_strategy(),
    ) {
        let mut backend = MemoryBackend::with_max_records(max_records);
        let keys: Vec<String> = raw_keys.into_iter().collect();
        let mut inserted: Vec<(String, u64)> = Vec::new();

        for (idx, key) in keys.iter().enumerate() {
            let res = backend.put(key, None, payload.clone());
            if idx < max_records {
                let gen_num = res
                    .map_err(|e| TestCaseError::fail(format!("put within quota failed: {e}")))?;
                inserted.push((key.clone(), gen_num));
            } else {
                prop_assert_eq!(res, Err(StoreError::QuotaExceeded));
            }
        }
        prop_assert_eq!(backend.len(), inserted.len());

        // In-place update on an existing key succeeds even when at quota.
        if let Some((existing_key, existing_gen)) = inserted.first() {
            let updated_gen = backend
                .put(existing_key, Some(*existing_gen), update_payload.clone())
                .map_err(|e| TestCaseError::fail(format!("in-place update at quota failed: {e}")))?;
            prop_assert!(updated_gen > *existing_gen);
            prop_assert_eq!(
                backend.get(existing_key),
                Ok(Some(Versioned {
                    generation: updated_gen,
                    bytes: update_payload,
                }))
            );
        }
    }

    #[test]
    fn memory_backend_transaction_rolls_back_on_error_and_commits_on_ok(
        base_key in key_strategy(),
        tx_key in key_strategy(),
        base_bytes in bytes_strategy(),
        tx_bytes in bytes_strategy(),
    ) {
        prop_assume!(base_key != tx_key);
        let mut backend = MemoryBackend::new();
        let g0 = backend
            .put(&base_key, None, base_bytes.clone())
            .map_err(|e| TestCaseError::fail(format!("seed put failed: {e}")))?;

        let failed: Result<(), StoreError> = backend.transaction(|tx| {
            let _ = tx.put(&tx_key, None, tx_bytes.clone())?;
            Err(StoreError::Conflict)
        });
        prop_assert_eq!(failed, Err(StoreError::Conflict));
        prop_assert_eq!(backend.len(), 1);
        prop_assert_eq!(backend.get(&tx_key), Ok(None));
        prop_assert_eq!(
            backend.get(&base_key),
            Ok(Some(Versioned {
                generation: g0,
                bytes: base_bytes,
            }))
        );

        let committed = backend
            .transaction(|tx| tx.put(&tx_key, None, tx_bytes.clone()))
            .map_err(|e| TestCaseError::fail(format!("commit tx failed: {e}")))?;
        prop_assert!(committed > g0);
        prop_assert_eq!(backend.len(), 2);
        prop_assert_eq!(
            backend.get(&tx_key),
            Ok(Some(Versioned {
                generation: committed,
                bytes: tx_bytes,
            }))
        );
    }

    #[test]
    fn memory_backend_unavailable_blocks_all_operations(
        key in key_strategy(),
        bytes in bytes_strategy(),
    ) {
        let mut backend = MemoryBackend::new();
        let g1 = backend
            .put(&key, None, bytes.clone())
            .map_err(|e| TestCaseError::fail(format!("setup put failed: {e}")))?;

        backend.set_unavailable(true);
        prop_assert_eq!(backend.get(&key), Err(StoreError::Unavailable));
        prop_assert_eq!(backend.put(&key, Some(g1), bytes.clone()), Err(StoreError::Unavailable));
        prop_assert_eq!(backend.delete(&key, g1), Err(StoreError::Unavailable));
        prop_assert_eq!(backend.scan(""), Err(StoreError::Unavailable));
        prop_assert_eq!(backend.retention_window("", None), Err(StoreError::Unavailable));
        prop_assert_eq!(
            backend.transaction(|_| Ok(())),
            Err(StoreError::Unavailable)
        );

        backend.set_unavailable(false);
        prop_assert_eq!(
            backend.get(&key),
            Ok(Some(Versioned {
                generation: g1,
                bytes,
            }))
        );
    }

    #[test]
    fn memory_backend_overwrite_advances_generation_without_cas(
        key in key_strategy(),
        initial in bytes_strategy(),
        corrupted in bytes_strategy(),
    ) {
        let mut backend = MemoryBackend::new();
        let g1 = backend
            .put(&key, None, initial)
            .map_err(|e| TestCaseError::fail(format!("initial put failed: {e}")))?;

        backend.overwrite(&key, corrupted.clone());
        let after = backend
            .get(&key)
            .map_err(|e| TestCaseError::fail(format!("get after overwrite failed: {e}")))?;
        let versioned = match after {
            Some(v) => v,
            None => return Err(TestCaseError::fail("record missing after overwrite")),
        };
        prop_assert!(versioned.generation > g1);
        prop_assert_eq!(versioned.bytes, corrupted);
        prop_assert_eq!(backend.delete(&key, g1), Err(StoreError::Stale));
    }

    #[test]
    fn memory_backend_scan_and_retention_window_prefix_isolation(
        prefix in prefix_strategy(),
        other_prefix in prefix_strategy(),
        suffixes in prop::collection::btree_set("[a-z0-9]{1,10}", 1..=6usize),
        payload in bytes_strategy(),
    ) {
        prop_assume!(prefix != other_prefix);
        let mut backend = MemoryBackend::new();
        let mut expected_keys: Vec<String> = Vec::new();
        for suffix in &suffixes {
            let k = format!("{prefix}{suffix}");
            backend
                .put(&k, None, payload.clone())
                .map_err(|e| TestCaseError::fail(format!("prefix put failed: {e}")))?;
            expected_keys.push(k);

            let other = format!("{other_prefix}{suffix}");
            backend
                .put(&other, None, payload.clone())
                .map_err(|e| TestCaseError::fail(format!("other prefix put failed: {e}")))?;
        }

        let scanned = backend
            .scan(&prefix)
            .map_err(|e| TestCaseError::fail(format!("scan failed: {e}")))?;
        let scanned_keys: Vec<String> = scanned.into_iter().map(|(k, _)| k).collect();
        prop_assert_eq!(&scanned_keys, &expected_keys);

        let bad_cursor = format!("{other_prefix}cursor");
        prop_assert_eq!(
            backend.retention_window(&prefix, Some(&bad_cursor)),
            Err(StoreError::Corrupt("retention cursor"))
        );

        let window = backend
            .retention_window(&prefix, None)
            .map_err(|e| TestCaseError::fail(format!("retention_window failed: {e}")))?;
        let window_keys: Vec<String> = window.into_iter().map(|(k, _)| k).collect();
        prop_assert_eq!(&window_keys, &expected_keys);
    }
}

#[test]
fn store_error_display_from_mapping_and_constants() {
    assert_eq!(RECORD_SCHEMA, "id/recommendation-store-record/v1");
    assert_eq!(format!("{}", StoreError::NotFound), "NotFound");
    assert_eq!(format!("{}", StoreError::Unauthorized), "Unauthorized");
    assert_eq!(format!("{}", StoreError::Stale), "Stale");
    assert_eq!(format!("{}", StoreError::Conflict), "Conflict");
    assert_eq!(format!("{}", StoreError::QuotaExceeded), "QuotaExceeded");
    assert_eq!(format!("{}", StoreError::Unavailable), "Unavailable");
    assert_eq!(format!("{}", StoreError::Retryable), "Retryable");
    assert_eq!(format!("{}", StoreError::Corrupt("bad")), "Corrupt: bad");

    assert_eq!(
        StoreError::from(RecommendationError::NotFound),
        StoreError::NotFound
    );
    assert_eq!(
        StoreError::from(RecommendationError::Unauthorized),
        StoreError::Unauthorized
    );
    assert_eq!(
        StoreError::from(RecommendationError::Conflict),
        StoreError::Conflict
    );
    assert_eq!(
        StoreError::from(RecommendationError::LegalHold),
        StoreError::Rejected(RecommendationError::LegalHold)
    );

    let key = IdempotencyKey(String::from("k1"));
    assert_eq!(key.0, "k1");
    let hold = HoldState {
        held: true,
        generation: Some(1),
    };
    assert!(hold.held);
    assert_eq!(hold.generation, Some(1));
    let _profile = STORE_ID_PROFILE;
}
