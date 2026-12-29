//! Integration tests for `OrderedCache` byte-budget eviction, pin semantics,
//! atomic `keep` rollback, reopen persistence, and input bounds.

use anyhow::{Result, ensure};
use id_store::ordered_cache::OrderedCache;
use tempfile::tempdir;

#[test]
fn fifo_eviction_and_reopen_persistence() -> Result<()> {
    let dir = tempdir()?;
    let db_path = dir.path().join("ordered-cache.redb");

    // Each entry costs key.len() + value.len() = 2 + 8 = 10 bytes.
    // Budget 25 holds 2 entries (20 bytes); inserting a 3rd evicts the oldest.
    {
        let cache = OrderedCache::open(&db_path, 25)?;
        assert_eq!(cache.put("k1", b"11111111")?, 0);
        assert_eq!(cache.put("k2", b"22222222")?, 0);
        assert_eq!(cache.put("k3", b"33333333")?, 1);

        assert_eq!(cache.get("k1")?, None);
        assert_eq!(cache.get("k2")?, Some(b"22222222".to_vec()));
        assert_eq!(cache.get("k3")?, Some(b"33333333".to_vec()));
    }

    // Reopening the backing redb file preserves surviving entries.
    let reopened = OrderedCache::open(&db_path, 25)?;
    assert_eq!(reopened.get("k1")?, None);
    assert_eq!(reopened.get("k2")?, Some(b"22222222".to_vec()));
    assert_eq!(reopened.get("k3")?, Some(b"33333333".to_vec()));
    Ok(())
}

#[test]
fn keep_pins_entries_blocks_mutation_and_rolls_back_atomically() -> Result<()> {
    let dir = tempdir()?;
    let db_path = dir.path().join("ordered-cache-keep.redb");
    let cache = OrderedCache::open(&db_path, 25)?;

    assert_eq!(cache.put("k1", b"11111111")?, 0);
    assert_eq!(cache.put("k2", b"22222222")?, 0);

    // Empty keep slice is rejected.
    ensure!(cache.keep(&[]).is_err(), "empty keep slice must fail");

    // Atomic rollback: if any key is missing, none of the keys are pinned.
    let partial = vec!["k1".to_owned(), "missing".to_owned()];
    ensure!(
        cache.keep(&partial).is_err(),
        "keep with missing key must fail atomically"
    );
    // Because rollback left k1 unkept, non-explicit remove still succeeds if we test
    // pin status indirectly via overwrite with different bytes.
    assert_eq!(cache.put("k1", b"aaaaaaaa")?, 0);

    // Now pin k1 cleanly.
    cache.keep(&["k1".to_owned()])?;

    // Identical bytes on a kept key are an idempotent no-op.
    assert_eq!(cache.put("k1", b"aaaaaaaa")?, 0);
    // Different bytes on a kept key must be rejected.
    ensure!(
        cache.put("k1", b"bbbbbbbb").is_err(),
        "overwriting kept key with different bytes must fail"
    );

    // Inserting k3 evicts unkept k2 rather than kept k1.
    assert_eq!(cache.put("k3", b"33333333")?, 1);
    assert_eq!(cache.get("k1")?, Some(b"aaaaaaaa".to_vec()));
    assert_eq!(cache.get("k2")?, None);
    assert_eq!(cache.get("k3")?, Some(b"33333333".to_vec()));

    // Non-explicit remove refuses kept key; explicit remove succeeds and frees budget.
    ensure!(
        cache.remove("k1", false).is_err(),
        "non-explicit remove on kept key must fail"
    );
    cache.remove("k1", true)?;
    assert_eq!(cache.get("k1")?, None);
    assert_eq!(cache.put("k4", b"44444444")?, 0);
    assert_eq!(cache.get("k4")?, Some(b"44444444".to_vec()));
    Ok(())
}

#[test]
fn input_validation_rejects_empty_oversized_and_over_budget_entries() -> Result<()> {
    let dir = tempdir()?;
    let db_path = dir.path().join("ordered-cache-bounds.redb");
    let cache = OrderedCache::open(&db_path, 200_000)?;

    ensure!(cache.put("", b"val").is_err(), "empty key must fail");

    let huge_key = "a".repeat(4097);
    ensure!(
        cache.put(&huge_key, b"v").is_err(),
        "key exceeding 4096 bytes must fail"
    );

    let huge_val = vec![0_u8; 128 * 1024 + 1];
    ensure!(
        cache.put("ok", &huge_val).is_err(),
        "value exceeding 128 KiB must fail"
    );

    let tight = OrderedCache::open(&dir.path().join("tight.redb"), 8)?;
    ensure!(
        tight.put("abcd", b"12345").is_err(),
        "entry larger than cache budget must fail"
    );
    Ok(())
}
