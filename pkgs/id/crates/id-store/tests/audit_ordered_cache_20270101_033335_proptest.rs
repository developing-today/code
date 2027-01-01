//! Property-based audit tests for `id_store::ordered_cache` (#4405, #5885, #10255, #9115).
//!
//! Producer batch: `id-store-audit-ordered-cache-20270101-033335-v1`
//! Model: `Gemini` (runtime exposes only the generic name `Gemini`)
//! Timestamp (UTC): `2027-01-01T03:33:35Z`
//! Timestamp (America/Chicago): `2026-12-31T21:33:35-06:00`

use id_store::ordered_cache::OrderedCache;
use proptest::prelude::*;

const MAX_KEY_BYTES: usize = 4096;
const MAX_ENTRY_BYTES: usize = 128 * 1024;

fn valid_key_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_.:/-]{1,64}"
}

fn small_payload_strategy() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=128)
}

fn err_fail(context: &str, err: impl std::fmt::Display) -> TestCaseError {
    TestCaseError::fail(format!("{context}: {err}"))
}

fn to_u64(val: usize) -> Result<u64, TestCaseError> {
    u64::try_from(val).map_err(|err| err_fail("usize to u64 conversion failed", err))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_key_length_boundaries_enforced(
        extra in 1usize..=64,
        val in small_payload_strategy(),
    ) {
        let dir = tempfile::tempdir().map_err(|err| err_fail("tempdir failed", err))?;
        let path = dir.path().join("ordered_cache.redb");
        let budget = to_u64(MAX_KEY_BYTES + val.len() + 64)?;
        let cache = OrderedCache::open(&path, budget)
            .map_err(|err| err_fail("open failed", err))?;

        // Empty key rejected across all operations.
        prop_assert!(cache.get("").is_err());
        prop_assert!(cache.get_binary("", 0).is_err());
        prop_assert!(cache.put("", &val).is_err());
        prop_assert!(cache.remove("", false).is_err());
        prop_assert!(cache.remove("", true).is_err());
        prop_assert!(cache.keep(&[String::new()]).is_err());

        // Overlong key (> 4096 bytes) rejected across all operations.
        let overlong = "k".repeat(MAX_KEY_BYTES + extra);
        prop_assert!(cache.get(&overlong).is_err());
        prop_assert!(cache.get_binary(&overlong, 0).is_err());
        prop_assert!(cache.put(&overlong, &val).is_err());
        prop_assert!(cache.remove(&overlong, false).is_err());
        prop_assert!(cache.keep(&[overlong]).is_err());

        // Exact boundary key (4096 bytes) accepted within budget.
        let exact_max = "m".repeat(MAX_KEY_BYTES);
        let evicted = cache
            .put(&exact_max, &val)
            .map_err(|err| err_fail("put max key failed", err))?;
        prop_assert_eq!(evicted, 0);
        let fetched = cache
            .get(&exact_max)
            .map_err(|err| err_fail("get max key failed", err))?;
        prop_assert_eq!(fetched, Some(val));
    }

    #[test]
    fn prop_put_get_roundtrip_and_reopen_persistence(
        key in valid_key_strategy(),
        value in small_payload_strategy(),
    ) {
        let dir = tempfile::tempdir().map_err(|err| err_fail("tempdir failed", err))?;
        let path = dir.path().join("ordered_cache.redb");
        let budget = to_u64(key.len() + value.len())?;

        {
            let cache = OrderedCache::open(&path, budget)
                .map_err(|err| err_fail("open failed", err))?;
            let debug_repr = format!("{cache:?}");
            prop_assert!(debug_repr.contains("OrderedCache"));

            let evicted = cache
                .put(&key, &value)
                .map_err(|err| err_fail("put failed", err))?;
            prop_assert_eq!(evicted, 0);
            let fetched = cache
                .get(&key)
                .map_err(|err| err_fail("get failed", err))?;
            prop_assert_eq!(fetched.as_deref(), Some(value.as_slice()));
        }

        let reopened = OrderedCache::open(&path, budget)
            .map_err(|err| err_fail("reopen failed", err))?;
        let persisted = reopened
            .get(&key)
            .map_err(|err| err_fail("get after reopen failed", err))?;
        prop_assert_eq!(persisted, Some(value));
    }

    #[test]
    fn prop_get_binary_tag_and_length_validation(
        key_bin in valid_key_strategy(),
        key_json in valid_key_strategy(),
        payload in small_payload_strategy(),
    ) {
        prop_assume!(key_bin != key_json);

        let dir = tempfile::tempdir().map_err(|err| err_fail("tempdir failed", err))?;
        let path = dir.path().join("ordered_cache.redb");
        let budget = to_u64(key_bin.len() + key_json.len() + (payload.len() + 1) * 2 + 64)?;
        let cache = OrderedCache::open(&path, budget)
            .map_err(|err| err_fail("open failed", err))?;

        let mut bin_row = Vec::with_capacity(payload.len() + 1);
        bin_row.push(0);
        bin_row.extend_from_slice(&payload);

        let mut json_row = Vec::with_capacity(payload.len() + 1);
        json_row.push(1);
        json_row.extend_from_slice(&payload);

        cache
            .put(&key_bin, &bin_row)
            .map_err(|err| err_fail("put bin_row failed", err))?;
        cache
            .put(&key_json, &json_row)
            .map_err(|err| err_fail("put json_row failed", err))?;

        let read_ok = cache
            .get_binary(&key_bin, payload.len())
            .map_err(|err| err_fail("get_binary valid failed", err))?;
        prop_assert_eq!(read_ok, Some(payload.clone()));

        // Wrong expected length rejected.
        prop_assert!(cache.get_binary(&key_bin, payload.len() + 1).is_err());

        // Non-binary tag prefix (1 instead of 0) rejected.
        prop_assert!(cache.get_binary(&key_json, payload.len()).is_err());

        // Expected length >= MAX_ENTRY rejected.
        prop_assert!(cache.get_binary(&key_bin, MAX_ENTRY_BYTES).is_err());

        // Missing key returns Ok(None).
        let missing = cache
            .get_binary("unwritten-binary-key", payload.len())
            .map_err(|err| err_fail("get_binary missing failed", err))?;
        prop_assert_eq!(missing, None);
    }

    #[test]
    fn prop_fifo_eviction_preserves_kept_rows_and_enforces_budget(
        v1 in prop::collection::vec(any::<u8>(), 4..=16),
        v2 in prop::collection::vec(any::<u8>(), 4..=16),
        v3 in prop::collection::vec(any::<u8>(), 4..=16),
    ) {
        let k1 = "k1";
        let k2 = "k2";
        let k3 = "k3";
        let cost1 = k1.len() + v1.len();
        let cost2 = k2.len() + v2.len();
        let cost3 = k3.len() + v3.len();

        // Budget fits (k1 + k2) and (k1 + k3), but not all three simultaneously.
        let min_two = cost1 + cost2.max(cost3);
        let all_three = cost1 + cost2 + cost3;
        prop_assume!(min_two < all_three);

        let dir = tempfile::tempdir().map_err(|err| err_fail("tempdir failed", err))?;
        let path = dir.path().join("ordered_cache.redb");
        let budget = to_u64(min_two)?;
        let cache = OrderedCache::open(&path, budget)
            .map_err(|err| err_fail("open failed", err))?;

        cache.put(k1, &v1).map_err(|err| err_fail("put k1 failed", err))?;
        cache.put(k2, &v2).map_err(|err| err_fail("put k2 failed", err))?;
        cache
            .keep(&[k1.to_owned()])
            .map_err(|err| err_fail("keep k1 failed", err))?;

        let evicted = cache
            .put(k3, &v3)
            .map_err(|err| err_fail("put k3 failed", err))?;
        prop_assert_eq!(evicted, 1);

        let got1 = cache.get(k1).map_err(|err| err_fail("get k1 failed", err))?;
        let got2 = cache.get(k2).map_err(|err| err_fail("get k2 failed", err))?;
        let got3 = cache.get(k3).map_err(|err| err_fail("get k3 failed", err))?;
        prop_assert_eq!(got1, Some(v1));
        prop_assert_eq!(got2, None);
        prop_assert_eq!(got3, Some(v3));

        // Keeping k3 too leaves zero evictable capacity for a new row exceeding remaining budget.
        cache
            .keep(&[k3.to_owned()])
            .map_err(|err| err_fail("keep k3 failed", err))?;
        let too_big = vec![0xAB; min_two];
        prop_assert!(cache.put("k4", &too_big).is_err());
        prop_assert!(
            cache
                .get(k1)
                .map_err(|err| err_fail("get k1 after refusal failed", err))?
                .is_some()
        );
        prop_assert!(
            cache
                .get(k3)
                .map_err(|err| err_fail("get k3 after refusal failed", err))?
                .is_some()
        );
    }

    #[test]
    fn prop_keep_atomicity_and_removal_semantics(
        key in valid_key_strategy(),
        missing_key in valid_key_strategy(),
        val_a in small_payload_strategy(),
        val_b in small_payload_strategy(),
    ) {
        prop_assume!(key != missing_key);
        prop_assume!(val_a != val_b);

        let dir = tempfile::tempdir().map_err(|err| err_fail("tempdir failed", err))?;
        let path = dir.path().join("ordered_cache.redb");
        let budget = to_u64(key.len() + val_a.len().max(val_b.len()) + 64)?;
        let cache = OrderedCache::open(&path, budget)
            .map_err(|err| err_fail("open failed", err))?;

        // Empty selection is rejected.
        prop_assert!(cache.keep(&[]).is_err());

        cache
            .put(&key, &val_a)
            .map_err(|err| err_fail("put initial failed", err))?;

        // Atomic keep rollback: missing dependency must not keep `key`.
        prop_assert!(cache.keep(&[key.clone(), missing_key]).is_err());
        cache
            .remove(&key, false)
            .map_err(|err| err_fail("non-explicit remove after rolled-back keep failed", err))?;
        prop_assert_eq!(
            cache.get(&key).map_err(|err| err_fail("get after remove failed", err))?,
            None
        );

        // Re-insert and keep atomically.
        cache
            .put(&key, &val_a)
            .map_err(|err| err_fail("re-put failed", err))?;
        cache
            .keep(&[key.clone()])
            .map_err(|err| err_fail("keep single failed", err))?;

        // Kept row: identical put succeeds with 0 evictions; different value is rejected.
        let same_evicted = cache
            .put(&key, &val_a)
            .map_err(|err| err_fail("idempotent kept put failed", err))?;
        prop_assert_eq!(same_evicted, 0);
        prop_assert!(cache.put(&key, &val_b).is_err());

        // Non-explicit remove rejected; explicit remove succeeds.
        prop_assert!(cache.remove(&key, false).is_err());
        cache
            .remove(&key, true)
            .map_err(|err| err_fail("explicit remove failed", err))?;
        prop_assert_eq!(
            cache
                .get(&key)
                .map_err(|err| err_fail("get after explicit remove failed", err))?,
            None
        );
    }

    #[test]
    fn prop_oversized_entry_leaves_cache_unchanged(
        key in valid_key_strategy(),
        val in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let dir = tempfile::tempdir().map_err(|err| err_fail("tempdir failed", err))?;
        let path = dir.path().join("ordered_cache.redb");
        let budget = to_u64(key.len() + val.len())?;
        let cache = OrderedCache::open(&path, budget)
            .map_err(|err| err_fail("open failed", err))?;

        cache
            .put(&key, &val)
            .map_err(|err| err_fail("put baseline failed", err))?;

        let over_budget = vec![0x55; key.len() + val.len() + 1];
        prop_assert!(cache.put("over", &over_budget).is_err());

        let over_max_entry = vec![0x77; MAX_ENTRY_BYTES + 1];
        prop_assert!(cache.put("huge", &over_max_entry).is_err());

        let preserved = cache
            .get(&key)
            .map_err(|err| err_fail("get preserved failed", err))?;
        prop_assert_eq!(preserved, Some(val));
    }
}
