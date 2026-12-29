//! Scale, eviction, quota, and persistence tests for [`id_store::ordered_cache::OrderedCache`].

#![allow(missing_docs)]

use anyhow::Result;
use id_store::ordered_cache::OrderedCache;

#[test]
fn ordered_cache_evicts_strictly_fifo_while_protecting_kept_entries() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("fifo_cache.redb");
    // Each entry ("kN" = 2 bytes + 4-byte payload = 6 bytes). Budget 18 holds 3 entries.
    let cache = OrderedCache::open(&path, 18)?;

    assert_eq!(cache.put("k1", b"aaaa")?, 0);
    assert_eq!(cache.put("k2", b"bbbb")?, 0);
    assert_eq!(cache.put("k3", b"cccc")?, 0);

    // Pin the oldest entry so eviction must skip k1 and evict k2 first.
    cache.keep(&["k1".to_owned()])?;

    assert_eq!(cache.put("k4", b"dddd")?, 1);
    assert_eq!(cache.get("k1")?.as_deref(), Some(b"aaaa".as_slice()));
    assert!(cache.get("k2")?.is_none());
    assert_eq!(cache.get("k3")?.as_deref(), Some(b"cccc".as_slice()));
    assert_eq!(cache.get("k4")?.as_deref(), Some(b"dddd".as_slice()));

    // Inserting a 12-byte entry ("k5" + 10 bytes) requires evicting both k3 and k4.
    assert_eq!(cache.put("k5", b"0123456789")?, 2);
    assert_eq!(cache.get("k1")?.as_deref(), Some(b"aaaa".as_slice()));
    assert!(cache.get("k3")?.is_none());
    assert!(cache.get("k4")?.is_none());
    assert_eq!(cache.get("k5")?.as_deref(), Some(b"0123456789".as_slice()));
    Ok(())
}

#[test]
fn ordered_cache_rejects_invalid_keys_and_oversized_entries_atomically() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bounds_cache.redb");
    let cache = OrderedCache::open(&path, 256 * 1024)?;

    assert_eq!(cache.put("seed", b"ok")?, 0);
    assert!(cache.put("", b"x").is_err());
    assert!(cache.get("").is_err());
    assert!(cache.remove("", true).is_err());

    let oversized_key = "k".repeat(4097);
    assert!(cache.put(&oversized_key, b"x").is_err());
    assert!(cache.get(&oversized_key).is_err());

    let oversized_val = vec![0xABu8; 128 * 1024 + 1];
    assert!(cache.put("big", &oversized_val).is_err());

    // Existing state must remain completely intact after rejected writes.
    assert_eq!(cache.get("seed")?.as_deref(), Some(b"ok".as_slice()));
    Ok(())
}

#[test]
fn ordered_cache_reopen_with_smaller_budget_preserves_kept_rows() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("shrink_cache.redb");
    {
        let cache = OrderedCache::open(&path, 32)?;
        assert_eq!(cache.put("pin1", b"123456")?, 0); // 10 bytes
        assert_eq!(cache.put("pin2", b"abcdef")?, 0); // 10 bytes
        cache.keep(&["pin1".to_owned(), "pin2".to_owned()])?;
    }

    // Reopen with a budget smaller than the already-kept 20 bytes.
    let cache = OrderedCache::open(&path, 12)?;
    assert_eq!(cache.get("pin1")?.as_deref(), Some(b"123456".as_slice()));
    assert_eq!(cache.get("pin2")?.as_deref(), Some(b"abcdef".as_slice()));

    // New writes fail quota because kept rows cannot be evicted.
    assert!(cache.put("new", b"1").is_err());
    // Non-explicit invalidation cannot drop kept rows.
    assert!(cache.remove("pin1", false).is_err());
    assert_eq!(cache.get("pin1")?.as_deref(), Some(b"123456".as_slice()));

    // Explicit removal frees space so new writes within the 12-byte budget succeed.
    cache.remove("pin1", true)?;
    cache.remove("pin2", true)?;
    assert_eq!(cache.put("fit", b"12345")?, 0);
    assert_eq!(cache.get("fit")?.as_deref(), Some(b"12345".as_slice()));
    Ok(())
}

#[test]
fn ordered_cache_keep_is_atomic_and_update_refreshes_fifo_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("atomic_cache.redb");
    let cache = OrderedCache::open(&path, 12)?;

    assert!(cache.keep(&[]).is_err());
    assert_eq!(cache.put("a", b"12345")?, 0); // 6 bytes
    assert_eq!(cache.put("b", b"67890")?, 0); // 6 bytes

    // Missing dependency rolls back the entire keep transaction.
    assert!(cache.keep(&["a".to_owned(), "missing".to_owned()]).is_err());

    // Updating "a" in place advances its FIFO order behind "b", so "b" evicts next.
    assert_eq!(cache.put("a", b"abcde")?, 0);
    assert_eq!(cache.put("c", b"vwxyz")?, 1);
    assert!(cache.get("b")?.is_none());
    assert_eq!(cache.get("a")?.as_deref(), Some(b"abcde".as_slice()));
    assert_eq!(cache.get("c")?.as_deref(), Some(b"vwxyz".as_slice()));

    // Kept row accepts idempotent put with identical bytes, rejects mutation.
    cache.keep(&["a".to_owned()])?;
    assert_eq!(cache.put("a", b"abcde")?, 0);
    assert!(cache.put("a", b"zzzzz").is_err());
    Ok(())
}
