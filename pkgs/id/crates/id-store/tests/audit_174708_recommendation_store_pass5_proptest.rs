//! Pass-5 property-based audit tests for `id_store::recommendation_store`
//! (Refs #10189, Refs #9140).
//!
//! Covers:
//! - `MemoryBackend::scan` prefix isolation, lexicographical ordering, and
//!   exact `Versioned` parity with `get` and `keys`.
//! - `MemoryBackend::with_max_records` quota enforcement on new keys,
//!   in-place update allowance at capacity, and slot reclamation after delete.
//! - `MemoryBackend::overwrite` behavior and atomic rollback/commit across
//!   mixed `put` + `delete` transactions.

use std::collections::BTreeMap;

use id_store::recommendation_store::{MemoryBackend, RecordBackend, StoreError};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `scan(prefix)` returns strictly keys matching `prefix` in sorted
    /// lexicographical order with exact `Versioned` records, and `keys()`
    /// matches the sorted union of all stored keys.
    #[test]
    fn prop_memory_backend_scan_prefix_isolation_and_lex_ordering(
        alpha_entries in prop::collection::btree_map("[a-z0-9]{1,8}", prop::collection::vec(any::<u8>(), 0..=32), 1..=6),
        beta_entries in prop::collection::btree_map("[a-z0-9]{1,8}", prop::collection::vec(any::<u8>(), 0..=32), 1..=6),
    ) {
        let mut backend = MemoryBackend::new();
        let mut expected_alpha = BTreeMap::new();
        let mut expected_all = Vec::new();

        for (suffix, bytes) in &alpha_entries {
            let key = format!("alpha/{suffix}");
            let version = backend
                .put(&key, None, bytes.clone())
                .map_err(|err| TestCaseError::fail(format!("put alpha failed: {err}")))?;
            expected_alpha.insert(key.clone(), (version, bytes.clone()));
            expected_all.push(key);
        }
        for (suffix, bytes) in &beta_entries {
            let key = format!("beta/{suffix}");
            backend
                .put(&key, None, bytes.clone())
                .map_err(|err| TestCaseError::fail(format!("put beta failed: {err}")))?;
            expected_all.push(key);
        }
        expected_all.sort();

        let scanned = backend
            .scan("alpha/")
            .map_err(|err| TestCaseError::fail(format!("scan alpha/ failed: {err}")))?;
        prop_assert_eq!(scanned.len(), expected_alpha.len());

        let mut prev_key: Option<&str> = None;
        for (k, v) in &scanned {
            prop_assert!(k.starts_with("alpha/"));
            if let Some(prev) = prev_key {
                prop_assert!(prev < k.as_str());
            }
            prev_key = Some(k.as_str());
            let (exp_ver, exp_bytes) = expected_alpha
                .get(k)
                .ok_or_else(|| TestCaseError::fail("unexpected scanned key"))?;
            prop_assert_eq!(v.generation, *exp_ver);
            prop_assert_eq!(&v.bytes, exp_bytes);
        }

        prop_assert_eq!(backend.keys(), expected_all);
        prop_assert_eq!(backend.len(), alpha_entries.len() + beta_entries.len());
    }

    /// `MemoryBackend::with_max_records(cap)` rejects new keys beyond `cap`
    /// with `StoreError::QuotaExceeded`, still permits conditional in-place
    /// updates at capacity, and reclaims capacity after conditional `delete`.
    #[test]
    fn prop_memory_backend_quota_cap_in_place_update_and_reclaim(
        cap in 1usize..=5usize,
        v1 in prop::collection::vec(any::<u8>(), 1..=24),
        v2 in prop::collection::vec(any::<u8>(), 1..=24),
    ) {
        let mut backend = MemoryBackend::with_max_records(cap);
        let mut first_ver = 0u64;
        for i in 0..cap {
            let ver = backend
                .put(&format!("rec/{i}"), None, v1.clone())
                .map_err(|err| TestCaseError::fail(format!("put {i} failed: {err}")))?;
            if i == 0 {
                first_ver = ver;
            }
        }
        prop_assert_eq!(backend.len(), cap);

        // Inserting a brand-new key at capacity fails with QuotaExceeded.
        prop_assert_eq!(
            backend.put("rec/overflow", None, v1.clone()),
            Err(StoreError::QuotaExceeded)
        );
        prop_assert_eq!(backend.len(), cap);

        // Updating an existing key at capacity succeeds and advances generation.
        let updated_ver = backend
            .put("rec/0", Some(first_ver), v2.clone())
            .map_err(|err| TestCaseError::fail(format!("in-place update at cap failed: {err}")))?;
        prop_assert!(updated_ver > first_ver);
        let stored0 = backend
            .get("rec/0")
            .map_err(|err| TestCaseError::fail(format!("get rec/0 failed: {err}")))?
            .ok_or_else(|| TestCaseError::fail("rec/0 missing after update"))?;
        prop_assert_eq!(stored0.bytes, v2);

        // Deleting rec/0 reclaims a slot for rec/overflow.
        backend
            .delete("rec/0", updated_ver)
            .map_err(|err| TestCaseError::fail(format!("delete rec/0 failed: {err}")))?;
        prop_assert_eq!(backend.len(), cap - 1);
        let new_ver = backend
            .put("rec/overflow", None, v1.clone())
            .map_err(|err| TestCaseError::fail(format!("put after reclaim failed: {err}")))?;
        prop_assert!(new_ver > updated_ver);
        prop_assert_eq!(backend.len(), cap);
    }

    /// `overwrite` mutates raw bytes without altering key cardinality, and
    /// failing mixed `put`+`delete` transactions roll back every change
    /// atomically while succeeding transactions commit all mutations.
    #[test]
    fn prop_memory_backend_overwrite_and_mixed_transaction_atomicity(
        b1 in prop::collection::vec(any::<u8>(), 1..=32),
        b2 in prop::collection::vec(any::<u8>(), 1..=32),
        corrupt_bytes in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let mut backend = MemoryBackend::new();
        let g1 = backend
            .put("tx/keep", None, b1.clone())
            .map_err(|err| TestCaseError::fail(format!("seed put failed: {err}")))?;

        // Failing transaction that both deletes tx/keep and inserts tx/new rolls back completely.
        let aborted: Result<(), StoreError> = backend.transaction(|tx| {
            tx.delete("tx/keep", g1)?;
            tx.put("tx/new", None, b2.clone())?;
            Err(StoreError::Conflict)
        });
        prop_assert_eq!(aborted, Err(StoreError::Conflict));
        prop_assert_eq!(backend.len(), 1);
        let keep = backend
            .get("tx/keep")
            .map_err(|err| TestCaseError::fail(format!("get tx/keep failed: {err}")))?
            .ok_or_else(|| TestCaseError::fail("tx/keep lost after rollback"))?;
        prop_assert_eq!(keep.generation, g1);
        prop_assert_eq!(keep.bytes, b1);
        prop_assert_eq!(backend.get("tx/new"), Ok(None));

        // Succeeding mixed transaction commits delete + insert atomically.
        let g2 = backend
            .transaction(|tx| {
                tx.delete("tx/keep", g1)?;
                tx.put("tx/new", None, b2.clone())
            })
            .map_err(|err| TestCaseError::fail(format!("commit tx failed: {err}")))?;
        prop_assert!(g2 > g1);
        prop_assert_eq!(backend.len(), 1);
        prop_assert_eq!(backend.get("tx/keep"), Ok(None));

        // overwrite replaces raw bytes in place without changing len().
        backend.overwrite("tx/new", corrupt_bytes.clone());
        prop_assert_eq!(backend.len(), 1);
        let overwritten = backend
            .get("tx/new")
            .map_err(|err| TestCaseError::fail(format!("get tx/new failed: {err}")))?
            .ok_or_else(|| TestCaseError::fail("tx/new missing after overwrite"))?;
        prop_assert_eq!(overwritten.bytes, corrupt_bytes);
    }
}
