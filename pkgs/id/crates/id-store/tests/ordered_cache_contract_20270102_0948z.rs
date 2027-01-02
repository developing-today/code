//! Contract tests for `id_store::ordered_cache::OrderedCache` (Refs #4405).

use anyhow::Result;
use id_store::ordered_cache::OrderedCache;

const MAX_KEY_BYTES: usize = 4096;
const MAX_ENTRY_BYTES: usize = 128 * 1024;

#[test]
fn ordered_cache_rejects_invalid_keys_and_oversize_entries() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cache = OrderedCache::open(&dir.path().join("bounds.redb"), 1024 * 1024)?;

    let too_long_key = "k".repeat(MAX_KEY_BYTES + 1);
    for bad_key in ["", too_long_key.as_str()] {
        assert!(cache.get(bad_key).is_err());
        assert!(cache.get_binary(bad_key, 4).is_err());
        assert!(cache.put(bad_key, b"v").is_err());
        assert!(cache.remove(bad_key, true).is_err());
        assert!(cache.keep(&[bad_key.to_owned()]).is_err());
    }

    let exact_key = "k".repeat(MAX_KEY_BYTES);
    assert_eq!(cache.put(&exact_key, b"ok")?, 0);
    assert_eq!(cache.get(&exact_key)?.as_deref(), Some(b"ok".as_slice()));

    let oversize_value = vec![0x5a_u8; MAX_ENTRY_BYTES + 1];
    assert!(cache.put("big", &oversize_value).is_err());
    assert!(cache.get_binary("big", MAX_ENTRY_BYTES).is_err());
    assert!(cache.keep(&[]).is_err());
    Ok(())
}

#[test]
fn ordered_cache_get_binary_validates_tag_and_exact_length() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cache = OrderedCache::open(&dir.path().join("binary.redb"), 64 * 1024)?;

    assert_eq!(cache.get_binary("absent", 4)?, None);

    // Binary prefix tag is 0u8; JSON prefix tag is 1u8.
    cache.put("bin-ok", &[0, 0xde, 0xad, 0xbe, 0xef])?;
    assert_eq!(
        cache.get_binary("bin-ok", 4)?,
        Some(vec![0xde, 0xad, 0xbe, 0xef])
    );
    assert!(cache.get_binary("bin-ok", 3).is_err());
    assert!(cache.get_binary("bin-ok", 5).is_err());

    cache.put("json-row", &[1, b'{', b'}'])?;
    assert!(cache.get_binary("json-row", 2).is_err());

    cache.put("empty-row", &[])?;
    assert!(cache.get_binary("empty-row", 0).is_err());

    cache.put("empty-bin", &[0])?;
    assert_eq!(cache.get_binary("empty-bin", 0)?, Some(Vec::new()));
    Ok(())
}

#[test]
fn ordered_cache_evicts_fifo_and_protects_kept_rows_across_reopen() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("fifo.redb");
    let cache = OrderedCache::open(&path, 12)?;

    // Each row costs key.len() + value.len() == 2 + 4 == 6 bytes (budget 12 holds 2 rows).
    assert_eq!(cache.put("k1", b"aaaa")?, 0);
    assert_eq!(cache.put("k2", b"bbbb")?, 0);

    // Atomic keep fails completely if any requested key is missing.
    assert!(
        cache
            .keep(&["k1".to_owned(), "missing".to_owned()])
            .is_err()
    );

    // Inserting k3 evicts oldest unkept row k1.
    assert_eq!(cache.put("k3", b"cccc")?, 1);
    assert_eq!(cache.get("k1")?, None);
    assert_eq!(cache.get("k2")?.as_deref(), Some(b"bbbb".as_slice()));
    assert_eq!(cache.get("k3")?.as_deref(), Some(b"cccc".as_slice()));

    // Keep k2 and verify idempotent put vs conflicting overwrite.
    cache.keep(&["k2".to_owned()])?;
    assert_eq!(cache.put("k2", b"bbbb")?, 0);
    assert!(cache.put("k2", b"diff").is_err());

    // Inserting k4 skips kept k2 and evicts k3.
    assert_eq!(cache.put("k4", b"dddd")?, 1);
    assert_eq!(cache.get("k2")?.as_deref(), Some(b"bbbb".as_slice()));
    assert_eq!(cache.get("k3")?, None);
    assert_eq!(cache.get("k4")?.as_deref(), Some(b"dddd".as_slice()));

    // Keeping k4 fills the entire budget with kept rows; new writes fail atomically.
    cache.keep(&["k4".to_owned()])?;
    assert!(cache.put("k5", b"eeee").is_err());
    assert_eq!(cache.get("k2")?.as_deref(), Some(b"bbbb".as_slice()));
    assert_eq!(cache.get("k4")?.as_deref(), Some(b"dddd".as_slice()));

    // Reopening with a smaller budget never discards kept rows.
    drop(cache);
    let reopened = OrderedCache::open(&path, 4)?;
    assert_eq!(reopened.get("k2")?.as_deref(), Some(b"bbbb".as_slice()));
    assert_eq!(reopened.get("k4")?.as_deref(), Some(b"dddd".as_slice()));
    Ok(())
}

#[test]
fn ordered_cache_remove_respects_explicit_flag_and_debug_format() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cache = OrderedCache::open(&dir.path().join("remove.redb"), 1024)?;

    let debug_text = format!("{cache:?}");
    assert!(debug_text.contains("OrderedCache"));
    assert!(debug_text.contains("1024"));

    // Removing an absent key is a no-op regardless of explicit flag.
    cache.remove("absent", false)?;
    cache.remove("absent", true)?;

    cache.put("unkept", b"123")?;
    cache.remove("unkept", false)?;
    assert_eq!(cache.get("unkept")?, None);

    cache.put("kept", b"456")?;
    cache.keep(&["kept".to_owned()])?;
    assert!(cache.remove("kept", false).is_err());
    assert_eq!(cache.get("kept")?.as_deref(), Some(b"456".as_slice()));

    cache.remove("kept", true)?;
    assert_eq!(cache.get("kept")?, None);
    Ok(())
}
