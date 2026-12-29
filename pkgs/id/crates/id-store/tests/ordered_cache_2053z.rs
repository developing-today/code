//! Integration tests for `id_store::ordered_cache` (#4405): key/entry bounds,
//! binary tag framing (`get_binary`), FIFO eviction under byte budgets,
//! atomic `keep` rollback, kept-row protection, and reopen persistence.

use anyhow::{Result, ensure};
use id_store::ordered_cache::OrderedCache;
use tempfile::tempdir;

#[test]
fn key_bounds_entry_size_cap_and_debug_format() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("bounds.redb");
    let cache = OrderedCache::open(&path, 256 * 1024)?;

    let debug_repr = format!("{cache:?}");
    assert!(debug_repr.contains("OrderedCache"));
    assert!(debug_repr.contains("budget"));

    // Empty keys and keys exceeding 4096 bytes are rejected across all entrypoints.
    ensure!(cache.get("").is_err(), "empty key get must fail");
    ensure!(cache.put("", b"x").is_err(), "empty key put must fail");
    ensure!(
        cache.remove("", true).is_err(),
        "empty key remove must fail"
    );

    let overlong_key = "k".repeat(4097);
    ensure!(
        cache.get(&overlong_key).is_err(),
        "overlong key get must fail"
    );
    ensure!(
        cache.put(&overlong_key, b"x").is_err(),
        "overlong key put must fail"
    );

    // Exact 4096-byte key succeeds; payload exceeding MAX_ENTRY (128 KiB) fails.
    let max_key = "m".repeat(4096);
    assert_eq!(cache.put(&max_key, b"ok")?, 0);
    assert_eq!(cache.get(&max_key)?, Some(b"ok".to_vec()));

    let too_large = vec![0xab_u8; 128 * 1024 + 1];
    ensure!(
        cache.put("oversized", &too_large).is_err(),
        "value exceeding 128 KiB must fail"
    );
    Ok(())
}

#[test]
fn get_binary_enforces_tag_prefix_and_exact_payload_length() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("binary.redb");
    let cache = OrderedCache::open(&path, 4096)?;

    assert_eq!(cache.get_binary("absent", 4)?, None);

    // Binary entries are prefixed with 0; JSON entries are prefixed with 1.
    assert_eq!(cache.put("bin-ok", &[0, 0xde, 0xad, 0xbe, 0xef])?, 0);
    assert_eq!(
        cache.get_binary("bin-ok", 4)?,
        Some(vec![0xde, 0xad, 0xbe, 0xef])
    );
    ensure!(
        cache.get_binary("bin-ok", 3).is_err(),
        "mismatched expected length must fail"
    );

    assert_eq!(cache.put("json-row", &[1, b'{', b'}'])?, 0);
    ensure!(
        cache.get_binary("json-row", 2).is_err(),
        "JSON-tagged row must be rejected by get_binary"
    );
    ensure!(
        cache.get_binary("bin-ok", 128 * 1024).is_err(),
        "expected >= MAX_ENTRY must fail"
    );
    Ok(())
}

#[test]
fn fifo_eviction_atomic_keep_and_smaller_budget_reopen_preserve_kept_rows() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("eviction.redb");

    // Each row costs key.len() (2) + value.len() (4) = 6 bytes.
    // Budget 12 holds 2 rows; a 3rd row evicts the oldest unkept row.
    {
        let cache = OrderedCache::open(&path, 12)?;
        assert_eq!(cache.put("k1", b"aaaa")?, 0);
        assert_eq!(cache.put("k2", b"bbbb")?, 0);

        // Atomic keep rolls back completely when any requested key is missing.
        ensure!(cache.keep(&[]).is_err(), "empty keep selection must fail");
        ensure!(
            cache.keep(&["k1".into(), "missing".into()]).is_err(),
            "missing dependency must roll back keep"
        );

        // Because keep rolled back, k1 is still evictable as the oldest FIFO entry.
        assert_eq!(cache.put("k3", b"cccc")?, 1);
        assert_eq!(cache.get("k1")?, None);
        assert_eq!(cache.get("k2")?, Some(b"bbbb".to_vec()));
        assert_eq!(cache.get("k3")?, Some(b"cccc".to_vec()));

        // Pin k2; identical overwrite is idempotent, differing overwrite fails.
        cache.keep(&["k2".into()])?;
        assert_eq!(cache.put("k2", b"bbbb")?, 0);
        ensure!(
            cache.put("k2", b"zzzz").is_err(),
            "kept row cannot be overwritten with different bytes"
        );
        ensure!(
            cache.remove("k2", false).is_err(),
            "non-explicit remove cannot delete a kept row"
        );
    }

    // Reopening with a smaller budget never discards kept rows, while blocking oversized writes.
    let reopened = OrderedCache::open(&path, 6)?;
    assert_eq!(reopened.get("k2")?, Some(b"bbbb".to_vec()));
    ensure!(
        reopened.put("k4", b"dddd").is_err(),
        "write that cannot fit alongside kept rows must fail"
    );
    reopened.remove("k2", true)?;
    assert_eq!(reopened.get("k2")?, None);
    assert_eq!(reopened.put("k4", b"dddd")?, 1);
    assert_eq!(reopened.get("k4")?, Some(b"dddd".to_vec()));
    Ok(())
}
