//! Cloud-scale and edge-case integration tests for `id_store::ordered_cache`.
//!
//! Covers key and entry size boundary validation, `get_binary` tag and exact
//! payload length verification, FIFO order advancement on unkept overwrite,
//! reopening with a tighter budget while preserving kept rows, and atomic
//! `keep` rollback plus explicit vs. non-explicit `remove` semantics.
//!
//! Refs #4405.

use id_store::ordered_cache::OrderedCache;
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const MAX_KEY_BYTES: usize = 4096;
const MAX_ENTRY_BYTES: usize = 128 * 1024;

#[test]
fn key_and_entry_size_boundary_validation() -> TestResult {
    let dir = tempdir()?;
    let path = dir.path().join("boundaries.redb");
    let cache = OrderedCache::open(&path, 512 * 1024)?;

    let oversized_key = "k".repeat(MAX_KEY_BYTES + 1);
    let max_key = "k".repeat(MAX_KEY_BYTES);

    // Empty and >4096-byte keys are rejected across all operations.
    assert!(cache.put("", b"v").is_err());
    assert!(cache.get("").is_err());
    assert!(cache.get_binary("", 1).is_err());
    assert!(cache.remove("", true).is_err());
    assert!(cache.keep(&[String::new()]).is_err());

    assert!(cache.put(&oversized_key, b"v").is_err());
    assert!(cache.get(&oversized_key).is_err());
    assert!(cache.get_binary(&oversized_key, 1).is_err());
    assert!(cache.remove(&oversized_key, true).is_err());
    assert!(cache.keep(&[oversized_key]).is_err());

    // Exact 4096-byte key succeeds when within budget.
    assert_eq!(cache.put(&max_key, b"ok")?, 0);
    assert_eq!(cache.get(&max_key)?, Some(b"ok".to_vec()));

    // Entry payload strictly above 128 KiB is rejected without mutating existing rows.
    let too_large_value = vec![0x5Au8; MAX_ENTRY_BYTES + 1];
    assert!(cache.put("big", &too_large_value).is_err());
    assert_eq!(cache.get("big")?, None);
    assert_eq!(cache.get(&max_key)?, Some(b"ok".to_vec()));

    // get_binary rejects expected length >= MAX_ENTRY_BYTES.
    assert!(cache.get_binary(&max_key, MAX_ENTRY_BYTES).is_err());
    Ok(())
}

#[test]
fn get_binary_tag_and_length_verification() -> TestResult {
    let dir = tempdir()?;
    let path = dir.path().join("binary.redb");
    let cache = OrderedCache::open(&path, 64 * 1024)?;

    // Missing key returns Ok(None).
    assert_eq!(cache.get_binary("absent", 4)?, None);

    // Binary tag 0 followed by 4 payload bytes succeeds on exact expected length.
    let mut tagged_bin = vec![0u8];
    tagged_bin.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    assert_eq!(cache.put("bin-row", &tagged_bin)?, 0);
    assert_eq!(
        cache.get_binary("bin-row", 4)?,
        Some(vec![0xDE, 0xAD, 0xBE, 0xEF])
    );
    // Mismatched expected length is rejected.
    assert!(cache.get_binary("bin-row", 3).is_err());
    assert!(cache.get_binary("bin-row", 5).is_err());

    // JSON tag 1 and empty payload rows are rejected by get_binary.
    assert_eq!(cache.put("json-row", b"\x01{}")?, 0);
    assert!(cache.get_binary("json-row", 2).is_err());

    assert_eq!(cache.put("empty-row", b"")?, 0);
    assert!(cache.get_binary("empty-row", 0).is_err());
    Ok(())
}

#[test]
fn overwrite_unkept_key_advances_fifo_order() -> TestResult {
    let dir = tempdir()?;
    let path = dir.path().join("fifo_overwrite.redb");
    // Budget 20 bytes: each ("kX" = 2 bytes + 8-byte value) costs 10 bytes.
    let cache = OrderedCache::open(&path, 20)?;

    assert_eq!(cache.put("k1", b"aaaaaaaa")?, 0);
    assert_eq!(cache.put("k2", b"bbbbbbbb")?, 0);

    // Overwriting k1 refreshes its value and moves its FIFO order past k2.
    assert_eq!(cache.put("k1", b"AAAAAAAA")?, 0);
    assert_eq!(cache.get("k1")?, Some(b"AAAAAAAA".to_vec()));

    // Inserting k3 now evicts k2 (the oldest order) instead of refreshed k1.
    assert_eq!(cache.put("k3", b"cccccccc")?, 1);
    assert_eq!(cache.get("k2")?, None);
    assert_eq!(cache.get("k1")?, Some(b"AAAAAAAA".to_vec()));
    assert_eq!(cache.get("k3")?, Some(b"cccccccc".to_vec()));
    Ok(())
}

#[test]
fn reopen_with_smaller_budget_preserves_kept_rows_and_blocks_overbudget_put() -> TestResult {
    let dir = tempdir()?;
    let path = dir.path().join("reopen_budget.redb");

    {
        let cache = OrderedCache::open(&path, 40)?;
        assert_eq!(cache.put("pin1", b"123456")?, 0); // cost 10
        assert_eq!(cache.put("pin2", b"abcdef")?, 0); // cost 10
        assert_eq!(cache.put("temp", b"zzzzzz")?, 0); // cost 10
        cache.keep(&["pin1".to_string(), "pin2".to_string()])?;
    }

    // Reopen with a 15-byte budget (smaller than 20 bytes of kept rows).
    let tightened = OrderedCache::open(&path, 15)?;
    assert!(format!("{tightened:?}").contains("OrderedCache"));
    assert_eq!(tightened.get("pin1")?, Some(b"123456".to_vec()));
    assert_eq!(tightened.get("pin2")?, Some(b"abcdef".to_vec()));
    assert_eq!(tightened.get("temp")?, Some(b"zzzzzz".to_vec()));

    // New put cannot fit even after evicting unkept rows; fails atomically without evicting temp.
    assert!(tightened.put("new1", b"xy").is_err());
    assert_eq!(tightened.get("temp")?, Some(b"zzzzzz".to_vec()));

    // Idempotent re-put of an identical kept value succeeds with 0 evictions.
    assert_eq!(tightened.put("pin1", b"123456")?, 0);
    // Mutating a kept key with different bytes is rejected.
    assert!(tightened.put("pin1", b"000000").is_err());
    assert_eq!(tightened.get("pin1")?, Some(b"123456".to_vec()));
    Ok(())
}

#[test]
fn keep_atomicity_and_explicit_remove_semantics() -> TestResult {
    let dir = tempdir()?;
    let path = dir.path().join("keep_remove.redb");
    let cache = OrderedCache::open(&path, 30)?;

    // Empty keep selection is rejected.
    assert!(cache.keep(&[]).is_err());

    assert_eq!(cache.put("r1", b"12345678")?, 0); // cost 10
    assert_eq!(cache.put("r2", b"abcdefgh")?, 0); // cost 10

    // Missing second key rolls back the entire keep transaction.
    assert!(
        cache
            .keep(&["r1".to_string(), "missing".to_string()])
            .is_err()
    );
    // Because rollback kept r1 unkept, non-explicit remove succeeds.
    cache.remove("r1", false)?;
    assert_eq!(cache.get("r1")?, None);

    // Removing a non-existent key is idempotent.
    cache.remove("does-not-exist", false)?;

    // Pinning r2 blocks non-explicit remove, but explicit remove deletes it.
    cache.keep(&["r2".to_string()])?;
    assert!(cache.remove("r2", false).is_err());
    assert_eq!(cache.get("r2")?, Some(b"abcdefgh".to_vec()));

    cache.remove("r2", true)?;
    assert_eq!(cache.get("r2")?, None);
    Ok(())
}
