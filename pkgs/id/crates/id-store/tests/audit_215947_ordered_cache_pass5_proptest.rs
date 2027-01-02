//! ABI.md drift audit (Run 266, 2027-01-02T07:03:55Z, model: Gemini [generic]):
//! Pure Rust host-side property test covering `id_store::ordered_cache`.
//! Verified zero FFI exports or Roc platform ABI symbols (`roc-web-wasm`/`roc-world` ABI.md); no code drift.
//!
//! Pass 5 Batch 20 (`215947`) property-based audit tests for `id_store::ordered_cache`.
//!
//! Covers `OrderedCache::open`, `put`/`get` persistence across reopen, `get_binary`
//! prefix-tag and exact-length verification, FIFO eviction under budget pressure,
//! `keep` atomicity and overwrite/eviction protection, and `remove` explicit release.

use id_store::ordered_cache::OrderedCache;
use proptest::prelude::*;
use tempfile::tempdir;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn put_get_and_reopen_roundtrip_within_budget(
        key in "[a-zA-Z0-9_:/.-]{1,48}",
        value in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let path = dir.path().join("ordered_cache_roundtrip.redb");
        let budget = u64::try_from(key.len() + value.len() + 64).unwrap_or(u64::MAX);

        let cache = OrderedCache::open(&path, budget)
            .map_err(|err| TestCaseError::fail(format!("OrderedCache::open failed: {err}")))?;
        // Hoisted out of `prop_assert!`: the macro re-expands its argument as a
        // format string, where captured identifiers are not available.
        let debug = format!("{cache:?}");
        prop_assert!(debug.contains("OrderedCache"));
        prop_assert_eq!(
            cache
                .get(&key)
                .map_err(|err| TestCaseError::fail(format!("get missing failed: {err}")))?,
            None
        );

        let evicted = cache
            .put(&key, &value)
            .map_err(|err| TestCaseError::fail(format!("put failed: {err}")))?;
        prop_assert_eq!(evicted, 0);
        prop_assert_eq!(
            cache
                .get(&key)
                .map_err(|err| TestCaseError::fail(format!("get present failed: {err}")))?,
            Some(value.clone())
        );
        drop(cache);

        // Reopen with a smaller budget still preserves persisted rows.
        let reopened = OrderedCache::open(&path, 1)
            .map_err(|err| TestCaseError::fail(format!("reopen failed: {err}")))?;
        prop_assert_eq!(
            reopened
                .get(&key)
                .map_err(|err| TestCaseError::fail(format!("reopened get failed: {err}")))?,
            Some(value)
        );
    }

    #[test]
    fn get_binary_enforces_zero_tag_and_exact_length(
        key in "[a-z][a-z0-9_-]{1,24}",
        payload in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let path = dir.path().join("ordered_cache_binary.redb");
        let cache = OrderedCache::open(&path, 4096)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        prop_assert_eq!(
            cache
                .get_binary(&key, payload.len())
                .map_err(|err| TestCaseError::fail(format!("get_binary absent failed: {err}")))?,
            None
        );

        let mut tagged_bin = Vec::with_capacity(1 + payload.len());
        tagged_bin.push(0_u8);
        tagged_bin.extend_from_slice(&payload);
        cache
            .put(&key, &tagged_bin)
            .map_err(|err| TestCaseError::fail(format!("put binary failed: {err}")))?;

        prop_assert_eq!(
            cache
                .get_binary(&key, payload.len())
                .map_err(|err| TestCaseError::fail(format!("get_binary exact failed: {err}")))?,
            Some(payload.clone())
        );
        prop_assert!(cache.get_binary(&key, payload.len() + 1).is_err());

        // A JSON-tagged (leading 1_u8) row must be rejected by get_binary.
        let json_key = format!("{key}-json");
        let mut tagged_json = Vec::with_capacity(1 + payload.len());
        tagged_json.push(1_u8);
        tagged_json.extend_from_slice(&payload);
        cache
            .put(&json_key, &tagged_json)
            .map_err(|err| TestCaseError::fail(format!("put json failed: {err}")))?;
        prop_assert!(cache.get_binary(&json_key, payload.len()).is_err());
    }

    #[test]
    fn kept_rows_survive_fifo_eviction_and_require_explicit_removal(
        kept_val in prop::collection::vec(any::<u8>(), 4..=32),
        other_val in prop::collection::vec(any::<u8>(), 4..=32),
        evict_val in prop::collection::vec(any::<u8>(), 4..=32),
    ) {
        prop_assume!(kept_val != other_val);
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let path = dir.path().join("ordered_cache_keep.redb");

        let k_kept = "k-kept";
        let k_old = "k-old";
        let k_new = "k-new";
        let kept_cost = k_kept.len() + kept_val.len();
        let old_cost = k_old.len() + evict_val.len();
        let new_cost = k_new.len() + evict_val.len();
        // Budget fits kept + 1 unkept entry, forcing eviction of k_old when k_new arrives.
        let budget = u64::try_from(kept_cost + old_cost.max(new_cost)).unwrap_or(u64::MAX);

        let cache = OrderedCache::open(&path, budget)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        cache
            .put(k_kept, &kept_val)
            .map_err(|err| TestCaseError::fail(format!("put kept failed: {err}")))?;
        cache
            .keep(&[k_kept.to_owned()])
            .map_err(|err| TestCaseError::fail(format!("keep failed: {err}")))?;

        // Idempotent overwrite with identical bytes succeeds; different bytes fail.
        prop_assert_eq!(
            cache
                .put(k_kept, &kept_val)
                .map_err(|err| TestCaseError::fail(format!("idempotent put failed: {err}")))?,
            0
        );
        prop_assert!(cache.put(k_kept, &other_val).is_err());

        // Fill remaining budget with k_old, then insert k_new to force FIFO eviction of k_old.
        cache
            .put(k_old, &evict_val)
            .map_err(|err| TestCaseError::fail(format!("put old failed: {err}")))?;
        let evicted = cache
            .put(k_new, &evict_val)
            .map_err(|err| TestCaseError::fail(format!("put new failed: {err}")))?;
        prop_assert_eq!(evicted, 1);
        prop_assert_eq!(
            cache
                .get(k_old)
                .map_err(|err| TestCaseError::fail(format!("get old failed: {err}")))?,
            None
        );
        prop_assert_eq!(
            cache
                .get(k_kept)
                .map_err(|err| TestCaseError::fail(format!("get kept failed: {err}")))?,
            Some(kept_val)
        );

        // Non-explicit removal fails for kept rows; explicit removal succeeds.
        prop_assert!(cache.remove(k_kept, false).is_err());
        prop_assert!(cache.remove(k_kept, true).is_ok());
        prop_assert_eq!(
            cache
                .get(k_kept)
                .map_err(|err| TestCaseError::fail(format!("get after explicit remove failed: {err}")))?,
            None
        );
    }

    #[test]
    fn keep_rolls_back_atomically_on_missing_dependency_and_rejects_bad_keys(
        present_key in "[a-z][a-z0-9_-]{1,20}",
        val in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let path = dir.path().join("ordered_cache_atomic.redb");
        let cache = OrderedCache::open(&path, 4096)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        // Invalid keys rejected.
        let oversized_key = "x".repeat(4097);
        prop_assert!(cache.get("").is_err());
        prop_assert!(cache.get(&oversized_key).is_err());
        prop_assert!(cache.put("", &val).is_err());
        prop_assert!(cache.put(&oversized_key, &val).is_err());
        prop_assert!(cache.remove("", true).is_err());
        prop_assert!(cache.keep(&[]).is_err());

        // Atomic keep rollback when a later key in the batch is missing.
        let missing_key = format!("{present_key}-missing");
        cache
            .put(&present_key, &val)
            .map_err(|err| TestCaseError::fail(format!("put present failed: {err}")))?;
        prop_assert!(cache.keep(&[present_key.clone(), missing_key]).is_err());

        // Because keep rolled back, present_key is still unkept and removable
        // with explicit=false.
        prop_assert!(cache.remove(&present_key, false).is_ok());
        prop_assert_eq!(
            cache
                .get(&present_key)
                .map_err(|err| TestCaseError::fail(format!("get after remove failed: {err}")))?,
            None
        );
    }
}
