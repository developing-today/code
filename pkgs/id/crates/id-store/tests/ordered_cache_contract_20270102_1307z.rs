//! Contract tests for `id_store::ordered_cache::OrderedCache` (Refs #4405).

use anyhow::Result;
use id_store::ordered_cache::OrderedCache;

#[test]
fn key_bounds_and_binary_framing_contracts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cache = OrderedCache::open(&dir.path().join("ordered.redb"), 4096)?;

    assert!(cache.get("").is_err());
    assert!(cache.put("", b"x").is_err());
    assert!(cache.remove("", true).is_err());

    let overlong_key = "k".repeat(4097);
    assert!(cache.get(&overlong_key).is_err());
    assert!(cache.put(&overlong_key, b"x").is_err());

    let max_key = "k".repeat(4096);
    assert!(cache.get(&max_key)?.is_none());

    assert!(cache.get_binary("absent", 4)?.is_none());
    assert!(cache.get_binary("absent", 128 * 1024).is_err());

    cache.put("bin", &[0, 10, 20, 30, 40])?;
    assert_eq!(cache.get_binary("bin", 4)?, Some(vec![10, 20, 30, 40]));
    assert!(cache.get_binary("bin", 3).is_err());

    // Prefix 1 denotes JSON rather than raw binary; get_binary must reject it.
    cache.put("json_row", &[1, b'{', b'}'])?;
    assert!(cache.get_binary("json_row", 2).is_err());
    assert_eq!(
        cache.get("json_row")?.as_deref(),
        Some([1, b'{', b'}'].as_slice())
    );

    Ok(())
}

#[test]
fn quota_fifo_eviction_atomic_keep_and_smaller_budget_reopen() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("quota.redb");
    let cache = OrderedCache::open(&path, 12)?;

    // Each row costs key.len() + value.len() = 2 + 4 = 6 bytes.
    assert_eq!(cache.put("k1", b"1111")?, 0);
    assert_eq!(cache.put("k2", b"2222")?, 0);

    // Atomic keep rejects empty slice and rolls back when any key is absent.
    assert!(cache.keep(&[]).is_err());
    assert!(
        cache
            .keep(&["k1".to_owned(), "missing".to_owned()])
            .is_err()
    );

    // Since keep rolled back, k1 is still evictable first (FIFO).
    assert_eq!(cache.put("k3", b"3333")?, 1);
    assert!(cache.get("k1")?.is_none());
    assert_eq!(cache.get("k2")?.as_deref(), Some(b"2222".as_slice()));
    assert_eq!(cache.get("k3")?.as_deref(), Some(b"3333".as_slice()));

    // Keep k2; idempotent put succeeds with 0 evictions, differing bytes fail.
    cache.keep(&["k2".to_owned()])?;
    assert_eq!(cache.put("k2", b"2222")?, 0);
    assert!(cache.put("k2", b"xxxx").is_err());

    // Non-explicit removal cannot drop a kept row; explicit removal can.
    assert!(cache.remove("k2", false).is_err());
    assert_eq!(cache.get("k2")?.as_deref(), Some(b"2222".as_slice()));

    // Oversize write fails atomically without evicting existing unkept rows.
    assert!(cache.put("k4", b"1234567").is_err());
    assert_eq!(cache.get("k3")?.as_deref(), Some(b"3333".as_slice()));

    // Reopening with a smaller budget never discards kept rows.
    drop(cache);
    let smaller = OrderedCache::open(&path, 4)?;
    assert_eq!(smaller.get("k2")?.as_deref(), Some(b"2222".as_slice()));
    smaller.remove("k2", true)?;
    assert!(smaller.get("k2")?.is_none());

    Ok(())
}
