//! Integration tests for `id_store::ordered_cache` (Refs #4405).

use std::error::Error;

use id_store::ordered_cache::OrderedCache;

#[test]
fn ordered_cache_binary_prefix_validation_and_key_bounds() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let cache = OrderedCache::open(&dir.path().join("ordered.redb"), 4_096)?;

    // Invalid keys are rejected on get, get_binary, put, keep, and remove.
    assert!(cache.get("").is_err());
    assert!(cache.get_binary("", 4).is_err());
    assert!(cache.put("", b"abc").is_err());
    assert!(cache.remove("", true).is_err());
    let oversized_key = "k".repeat(4_097);
    assert!(cache.get(&oversized_key).is_err());
    assert!(cache.put(&oversized_key, b"x").is_err());

    // Missing key returns None.
    assert_eq!(cache.get("absent")?, None);
    assert_eq!(cache.get_binary("absent", 4)?, None);

    // Binary prefix 0 succeeds when expected length matches; JSON prefix 1 fails get_binary.
    let mut bin_row = vec![0u8];
    bin_row.extend_from_slice(b"hello");
    assert_eq!(cache.put("bin-1", &bin_row)?, 0);
    assert_eq!(cache.get_binary("bin-1", 5)?, Some(b"hello".to_vec()));
    assert!(cache.get_binary("bin-1", 4).is_err());
    assert!(cache.get_binary("bin-1", 128 * 1024).is_err());

    let mut json_row = vec![1u8];
    json_row.extend_from_slice(b"{}");
    assert_eq!(cache.put("json-1", &json_row)?, 0);
    assert!(cache.get_binary("json-1", 2).is_err());
    assert_eq!(cache.get("json-1")?, Some(json_row));

    Ok(())
}

#[test]
fn ordered_cache_fifo_eviction_and_kept_retention_across_reopen() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let db_path = dir.path().join("quota.redb");

    // Each entry costs key.len() + value.len() = 2 + 4 = 6 bytes; budget 12 holds 2 rows.
    let cache = OrderedCache::open(&db_path, 12)?;
    assert_eq!(cache.put("k1", b"aaaa")?, 0);
    assert_eq!(cache.put("k2", b"bbbb")?, 0);

    // Keep k1 so FIFO eviction skips it and evicts k2 instead.
    assert!(cache.keep(&[]).is_err());
    assert!(
        cache
            .keep(&[String::from("k1"), String::from("missing")])
            .is_err()
    );
    cache.keep(&[String::from("k1")])?;

    assert_eq!(cache.put("k3", b"cccc")?, 1);
    assert_eq!(cache.get("k1")?, Some(b"aaaa".to_vec()));
    assert_eq!(cache.get("k2")?, None);
    assert_eq!(cache.get("k3")?, Some(b"cccc".to_vec()));

    // Kept row rejects overwrite with different bytes, allows idempotent same bytes.
    assert!(cache.put("k1", b"zzzz").is_err());
    assert_eq!(cache.put("k1", b"aaaa")?, 0);

    // Reopening with a smaller budget never discards kept rows, and non-explicit remove fails.
    drop(cache);
    let reopened = OrderedCache::open(&db_path, 6)?;
    assert_eq!(reopened.get("k1")?, Some(b"aaaa".to_vec()));
    assert!(reopened.remove("k1", false).is_err());
    reopened.remove("k1", true)?;
    assert_eq!(reopened.get("k1")?, None);

    Ok(())
}
