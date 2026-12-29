//! Private native-host storage for the shared ordered graph reader.
//!
//! Public rows only. Authorization, immutable identity checks and freshness
//! still run in the reader. Neither redb nor retention implies eligibility.

use std::path::Path;

use anyhow::{Result, ensure};
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};

const DATA: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("ordered_data_v1");
// FIFO insertion number, logical bytes and explicit retention. Only this
// bounded index needs scanning when making room, never the payload rows.
const META: TableDefinition<'static, &'static str, (u64, u64, u8)> =
    TableDefinition::new("ordered_meta_v1");
const MAX_ROWS: usize = 2048;
const MAX_ENTRY: usize = 128 * 1024;

/// One host-owned public cache. Quota counts logical key and value bytes.
/// The caller owns the database directory and its filesystem permissions.
pub struct OrderedCache {
    db: Database,
    budget: u64,
}

impl std::fmt::Debug for OrderedCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OrderedCache")
            .field("budget", &self.budget)
            .finish_non_exhaustive()
    }
}

fn checked(key: &str) -> Result<()> {
    ensure!(!key.is_empty() && key.len() <= 4096, "invalid cache key");
    Ok(())
}

impl OrderedCache {
    /// Open this host's file. A smaller new budget never discards kept rows.
    pub fn open(path: &Path, budget: u64) -> Result<Self> {
        let db = Database::create(path)?;
        let tx = db.begin_write()?;
        tx.open_table(DATA)?;
        tx.open_table(META)?;
        tx.commit()?;
        Ok(Self { db, budget })
    }

    /// Return untrusted bytes for the host to verify.
    pub fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        checked(key)?;
        let tx = self.db.begin_read()?;
        let data = tx.open_table(DATA)?;
        let row = data.get(key)?;
        Ok(row.map(|entry| entry.value().to_vec()))
    }

    /// Read a raw binary row written by the native ordered reader. Check its
    /// tag and exact payload length before copying from the database. The
    /// caller still verifies the bytes against its admitted content hash.
    ///
    /// # Errors
    /// Rejects invalid keys, malformed or mismatched rows and storage errors.
    pub fn get_binary(&self, key: &str, expected: usize) -> Result<Option<Vec<u8>>> {
        checked(key)?;
        ensure!(expected < MAX_ENTRY, "invalid binary length");
        let tx = self.db.begin_read()?;
        let data = tx.open_table(DATA)?;
        let Some(row) = data.get(key)? else {
            return Ok(None);
        };
        // native-ordered-cache.mjs prefixes bytes with 0 and JSON with 1.
        let Some(bytes) = row.value().strip_prefix(&[0]) else {
            anyhow::bail!("expected a binary cache entry");
        };
        ensure!(bytes.len() == expected, "wrong binary length");
        Ok(Some(bytes.to_vec()))
    }

    /// Write one row or leave the entire cache unchanged. The count is the
    /// number of unkept rows evicted. Kept rows cannot be overwritten.
    pub fn put(&self, key: &str, value: &[u8]) -> Result<usize> {
        checked(key)?;
        ensure!(value.len() <= MAX_ENTRY, "entry too large");
        let cost = u64::try_from(key.len() + value.len())?;
        let tx = self.db.begin_write()?;
        let mut evicted = 0;
        {
            let mut data = tx.open_table(DATA)?;
            let mut meta = tx.open_table(META)?;
            if let Some(row) = meta.get(key)?
                && row.value().2 != 0
            {
                ensure!(data.get(key)?.is_some_and(|v| v.value() == value), "kept");
                return Ok(0);
            }
            ensure!(cost <= self.budget, "quota");
            let mut total = cost;
            let mut count = 1;
            let mut newest = 0;
            let mut candidates = Vec::new();
            for row in meta.iter()? {
                let (k, m) = row?;
                let (order, size, kept) = m.value();
                newest = newest.max(order);
                if k.value() == key {
                    continue;
                }
                total = total
                    .checked_add(size)
                    .ok_or_else(|| anyhow::anyhow!("quota"))?;
                count += 1;
                if kept == 0 {
                    candidates.push((order, k.value().to_owned(), size));
                }
            }
            if total > self.budget || count > MAX_ROWS {
                candidates.sort_unstable();
                for (_, old, size) in candidates {
                    data.remove(old.as_str())?;
                    meta.remove(old.as_str())?;
                    evicted += 1;
                    count -= 1;
                    total -= size;
                    if total <= self.budget && count <= MAX_ROWS {
                        break;
                    }
                }
            }
            ensure!(total <= self.budget && count <= MAX_ROWS, "quota");
            let next = newest
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("order exhausted"))?;
            data.insert(key, value)?;
            meta.insert(key, (next, cost, 0))?;
        }
        tx.commit()?;
        Ok(evicted)
    }

    /// Retain a verified selection atomically. The host resolves any names
    /// before passing exact keys. A missing dependency rolls the request back.
    pub fn keep(&self, keys: &[String]) -> Result<()> {
        ensure!(
            !keys.is_empty() && keys.len() <= MAX_ROWS,
            "invalid selection"
        );
        let tx = self.db.begin_write()?;
        {
            let mut meta = tx.open_table(META)?;
            for key in keys {
                checked(key)?;
                let (order, cost, _) = meta
                    .get(key.as_str())?
                    .ok_or_else(|| anyhow::anyhow!("missing"))?
                    .value();
                meta.insert(key.as_str(), (order, cost, 1))?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Remove one row. A normal invalidation cannot release a user's keep.
    pub fn remove(&self, key: &str, explicit: bool) -> Result<()> {
        checked(key)?;
        let tx = self.db.begin_write()?;
        {
            let mut meta = tx.open_table(META)?;
            ensure!(
                explicit || meta.get(key)?.is_none_or(|v| v.value().2 == 0),
                "kept"
            );
            meta.remove(key)?;
            tx.open_table(DATA)?.remove(key)?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_atomic_pressure_and_reopen() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("cache.redb");
        let store = OrderedCache::open(&path, 10)?;
        store.put("a", b"1234")?;
        store.put("b", b"5678")?;
        assert!(store.keep(&["a".into(), "missing".into()]).is_err());
        assert_eq!(store.put("c", b"9012")?, 1);
        assert!(store.get("a")?.is_none());
        store.keep(&["b".into()])?;
        drop(store);
        let store = OrderedCache::open(&path, 10)?;
        assert!(store.put("d", b"12345").is_err());
        assert_eq!(store.get("c")?.as_deref(), Some(b"9012".as_slice()));
        assert_eq!(store.put("e", b"3210")?, 1);
        assert!(store.get("c")?.is_none());
        assert!(store.put("b", b"0000").is_err());
        assert_eq!(store.put("b", b"5678")?, 0);
        assert!(store.remove("b", false).is_err());
        assert_eq!(store.get("b")?.as_deref(), Some(b"5678".as_slice()));
        store.remove("b", true)?;
        assert!(store.get("b")?.is_none());
        Ok(())
    }
}
