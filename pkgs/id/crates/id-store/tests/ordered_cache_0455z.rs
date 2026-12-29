//! Additive integration tests for `id_store::ordered_cache::OrderedCache`
//! binary row tag/length validation, quota pressure under kept rows, and
//! `Debug` observability (`#25105`).

use anyhow::{Result, bail};
use id_store::ordered_cache::OrderedCache;

#[test]
fn get_binary_verifies_zero_prefix_tag_and_exact_payload_length() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("binary_cache_0455z.redb");
    let cache = OrderedCache::open(&path, 256 * 1024)?;

    // Missing key returns Ok(None).
    assert_eq!(cache.get_binary("missing-key", 4)?, None);

    // Tag 0 prefix marks a binary row; get_binary strips the 1-byte tag.
    let mut binary_row = vec![0u8];
    binary_row.extend_from_slice(b"raw-bytes");
    assert_eq!(cache.put("bin/item-1", &binary_row)?, 0);
    assert_eq!(
        cache.get_binary("bin/item-1", 9)?,
        Some(b"raw-bytes".to_vec())
    );

    // Mismatched expected length must fail cleanly.
    if cache.get_binary("bin/item-1", 8).is_ok() {
        bail!("expected wrong binary length to be rejected");
    }
    if cache.get_binary("bin/item-1", 10).is_ok() {
        bail!("expected over-reported binary length to be rejected");
    }

    // Tag 1 prefix marks JSON and must be rejected by get_binary.
    let mut json_row = vec![1u8];
    json_row.extend_from_slice(br#"{"ok":true}"#);
    assert_eq!(cache.put("json/item-1", &json_row)?, 0);
    if cache.get_binary("json/item-1", 11).is_ok() {
        bail!("expected JSON-tagged entry to be rejected by get_binary");
    }

    // Expected length >= MAX_ENTRY (128 KiB) must be rejected before reading.
    if cache.get_binary("bin/item-1", 128 * 1024).is_ok() {
        bail!("expected expected >= MAX_ENTRY to be rejected");
    }
    Ok(())
}

#[test]
fn quota_pressure_respects_kept_rows_and_exposes_budget_in_debug() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("quota_cache_0455z.redb");
    // Budget 24 bytes: each entry "kN" (2) + 6-byte payload = 8 bytes -> 3 entries max.
    let cache = OrderedCache::open(&path, 24)?;

    let dbg_str = format!("{cache:?}");
    assert!(dbg_str.contains("OrderedCache"));
    assert!(dbg_str.contains("24"));

    assert_eq!(cache.put("k1", b"111111")?, 0);
    assert_eq!(cache.put("k2", b"222222")?, 0);
    assert_eq!(cache.put("k3", b"333333")?, 0);
    cache.keep(&["k1".to_owned(), "k2".to_owned(), "k3".to_owned()])?;

    // With all 24 bytes pinned, inserting any new entry must fail quota atomically.
    if cache.put("k4", b"444444").is_ok() {
        bail!("expected quota refusal when all rows are kept");
    }
    // Non-explicit invalidation cannot remove kept rows.
    if cache.remove("k1", false).is_ok() {
        bail!("expected non-explicit remove of kept row to fail");
    }
    assert_eq!(cache.get("k1")?.as_deref(), Some(b"111111".as_slice()));

    // Explicit removal releases k1 and allows k4 to fit without evicting k2 or k3.
    cache.remove("k1", true)?;
    assert_eq!(cache.put("k4", b"444444")?, 0);
    assert!(cache.get("k1")?.is_none());
    assert_eq!(cache.get("k2")?.as_deref(), Some(b"222222".as_slice()));
    assert_eq!(cache.get("k3")?.as_deref(), Some(b"333333".as_slice()));
    assert_eq!(cache.get("k4")?.as_deref(), Some(b"444444".as_slice()));
    Ok(())
}
