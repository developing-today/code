//! Integration tests for `id_store::ordered_cache` covering quota-bounded FIFO
//! eviction, binary-tagged `get_binary` validation, atomic `keep` retention and
//! rollback on missing keys, and explicit vs. non-explicit `remove` guards.
//!
//! Refs #4405.

use id_store::ordered_cache::OrderedCache;
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn put_get_and_fifo_eviction_under_tight_budget() -> TestResult {
    let dir = tempdir()?;
    let db_path = dir.path().join("ordered_cache.redb");
    // Budget 24 bytes: each entry ("k1" + 8 bytes) costs 10 bytes, so 2 fit
    // and inserting a 3rd evicts the oldest unkept entry ("k1").
    let cache = OrderedCache::open(&db_path, 24)?;
    assert!(format!("{cache:?}").contains("OrderedCache"));

    assert_eq!(cache.get("k1")?, None);
    assert_eq!(cache.put("k1", b"12345678")?, 0);
    assert_eq!(cache.put("k2", b"abcdefgh")?, 0);
    assert_eq!(cache.get("k1")?, Some(b"12345678".to_vec()));
    assert_eq!(cache.get("k2")?, Some(b"abcdefgh".to_vec()));

    let evicted = cache.put("k3", b"ijklmnop")?;
    assert_eq!(evicted, 1);
    assert_eq!(cache.get("k1")?, None);
    assert_eq!(cache.get("k2")?, Some(b"abcdefgh".to_vec()));
    assert_eq!(cache.get("k3")?, Some(b"ijklmnop".to_vec()));

    // Single entry exceeding total budget is rejected without mutating cache.
    assert!(cache.put("huge", &[0u8; 32]).is_err());
    assert_eq!(cache.get("k2")?, Some(b"abcdefgh".to_vec()));
    assert_eq!(cache.get("k3")?, Some(b"ijklmnop".to_vec()));
    Ok(())
}

#[test]
fn get_binary_validates_prefix_tag_and_exact_length() -> TestResult {
    let dir = tempdir()?;
    let cache = OrderedCache::open(&dir.path().join("bin.redb"), 4096)?;

    // Prefix 0 = binary payload, prefix 1 = JSON payload.
    cache.put("bin-ok", &[0, 10, 20, 30, 40])?;
    cache.put("json-row", &[1, b'{', b'}'])?;

    assert_eq!(cache.get_binary("missing", 4)?, None);
    assert_eq!(cache.get_binary("bin-ok", 4)?, Some(vec![10, 20, 30, 40]));
    // Wrong expected length must error.
    assert!(cache.get_binary("bin-ok", 3).is_err());
    // Non-binary (JSON tag 1) must error.
    assert!(cache.get_binary("json-row", 2).is_err());
    // Empty key must error.
    assert!(cache.get_binary("", 4).is_err());
    Ok(())
}

#[test]
fn keep_protects_from_eviction_overwrite_and_non_explicit_remove() -> TestResult {
    let dir = tempdir()?;
    let cache = OrderedCache::open(&dir.path().join("keep.redb"), 24)?;

    cache.put("k1", b"12345678")?;
    cache.put("k2", b"abcdefgh")?;

    // Atomic keep fails and rolls back if any key in the selection is missing.
    assert!(cache.keep(&["k1".to_owned(), "nope".to_owned()]).is_err());
    // Empty selection is rejected.
    assert!(cache.keep(&[]).is_err());

    // Keep k1 cleanly.
    cache.keep(&["k1".to_owned()])?;

    // Putting identical bytes to a kept key is a no-op; different bytes fail.
    assert_eq!(cache.put("k1", b"12345678")?, 0);
    assert!(cache.put("k1", b"DIFFEREN").is_err());

    // Inserting k3 must evict unkept k2 rather than kept k1.
    assert_eq!(cache.put("k3", b"ijklmnop")?, 1);
    assert_eq!(cache.get("k1")?, Some(b"12345678".to_vec()));
    assert_eq!(cache.get("k2")?, None);
    assert_eq!(cache.get("k3")?, Some(b"ijklmnop".to_vec()));

    // Non-explicit remove cannot delete kept k1, but explicit remove can.
    assert!(cache.remove("k1", false).is_err());
    assert_eq!(cache.get("k1")?, Some(b"12345678".to_vec()));
    cache.remove("k1", true)?;
    assert_eq!(cache.get("k1")?, None);
    Ok(())
}
