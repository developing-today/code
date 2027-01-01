//! Contract tests for `id_store::ordered_cache::OrderedCache` covering key
//! validation, binary framing checks, FIFO quota eviction, atomic keep
//! rollback, and reopen persistence under tightened budgets.
//!
//! Refs #4405.

use anyhow::Result;
use id_store::ordered_cache::OrderedCache;

#[test]
fn key_bounds_and_binary_framing_enforced() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("ordered_cache_framing.redb");
    let cache = OrderedCache::open(&path, 16_384)?;

    // Empty and overlong (>4096 bytes) keys are rejected across operations.
    assert!(cache.get("").is_err());
    assert!(cache.put("", b"v").is_err());
    let max_key = "k".repeat(4096);
    assert_eq!(cache.put(&max_key, b"ok")?, 0);
    assert_eq!(cache.get(&max_key)?.as_deref(), Some(b"ok".as_slice()));

    let overlong_key = "k".repeat(4097);
    assert!(cache.get(&overlong_key).is_err());
    assert!(cache.put(&overlong_key, b"x").is_err());
    assert!(cache.remove(&overlong_key, true).is_err());

    // Binary rows use leading 0x00 tag; JSON rows use 0x01 tag.
    assert_eq!(cache.get_binary("absent", 4)?, None);
    cache.put("bin-row", b"\x00abcd")?;
    assert_eq!(
        cache.get_binary("bin-row", 4)?.as_deref(),
        Some(b"abcd".as_slice())
    );
    assert!(cache.get_binary("bin-row", 3).is_err());
    assert!(cache.get_binary("bin-row", 128 * 1024).is_err());

    cache.put("json-row", b"\x01{}")?;
    assert!(cache.get_binary("json-row", 2).is_err());
    Ok(())
}

#[test]
fn fifo_eviction_respects_kept_rows_and_atomic_keep_rolls_back() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("ordered_cache_quota.redb");
    // Budget 12 bytes: each (1-byte key + 3-byte value) costs 4 bytes -> max 3 rows.
    let cache = OrderedCache::open(&path, 12)?;

    assert_eq!(cache.put("a", b"111")?, 0);
    assert_eq!(cache.put("b", b"222")?, 0);
    assert_eq!(cache.put("c", b"333")?, 0);

    // Empty keep selection and missing-key keep selection both fail atomically.
    assert!(cache.keep(&[]).is_err());
    assert!(
        cache
            .keep(&[String::from("a"), String::from("does-not-exist")])
            .is_err()
    );

    // Because atomic keep rolled back, "a" is still unkept and evicted first (FIFO).
    assert_eq!(cache.put("d", b"444")?, 1);
    assert_eq!(cache.get("a")?, None);
    assert_eq!(cache.get("b")?.as_deref(), Some(b"222".as_slice()));

    // Keep "b" and "c"; inserting "e" must evict unkept "d" instead of older kept "b".
    cache.keep(&[String::from("b"), String::from("c")])?;
    assert_eq!(cache.put("e", b"555")?, 1);
    assert_eq!(cache.get("d")?, None);
    assert_eq!(cache.get("b")?.as_deref(), Some(b"222".as_slice()));
    assert_eq!(cache.get("c")?.as_deref(), Some(b"333".as_slice()));

    // Kept rows cannot be overwritten with different bytes, but identical re-put is a no-op.
    assert!(cache.put("b", b"999").is_err());
    assert_eq!(cache.put("b", b"222")?, 0);

    // Non-explicit removal refuses kept rows; explicit removal releases them.
    assert!(cache.remove("b", false).is_err());
    cache.remove("b", true)?;
    assert_eq!(cache.get("b")?, None);
    Ok(())
}

#[test]
fn reopen_with_smaller_budget_preserves_kept_rows_and_rejects_oversize_puts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("ordered_cache_reopen.redb");
    {
        let cache = OrderedCache::open(&path, 16)?;
        cache.put("k1", b"aaaa")?; // cost 6
        cache.put("k2", b"bbbb")?; // cost 6
        cache.keep(&[String::from("k1"), String::from("k2")])?;
    }

    // Reopen with a smaller budget (8 bytes < 12 kept bytes): kept rows remain readable.
    let smaller = OrderedCache::open(&path, 8)?;
    assert_eq!(smaller.get("k1")?.as_deref(), Some(b"aaaa".as_slice()));
    assert_eq!(smaller.get("k2")?.as_deref(), Some(b"bbbb".as_slice()));
    // Any new unkept write fails quota without evicting kept rows.
    assert!(smaller.put("k3", b"cc").is_err());
    assert_eq!(smaller.get("k1")?.as_deref(), Some(b"aaaa".as_slice()));
    Ok(())
}
