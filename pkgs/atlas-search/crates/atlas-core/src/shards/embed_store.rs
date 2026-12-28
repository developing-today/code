//! The in-shard tier of the query-embedding cache (#34352, tier
//! (a) of the two-tier design; the §3.1 cache in
//! [`crate::embed_cache`] is the seam this plugs into).
//!
//! A repeat query's embedding is looked up in the shard layer
//! itself — a `query_embedding_cache` table inside every scan
//! shard, with the same schema, key and blob format as the §3.1
//! shared Turso tier — so the lookup rides the transports the
//! fan-out already holds and no separate cache database exists to
//! provision, token, or keep in step with the corpus.
//!
//! Semantics, all best-effort per the [`SharedEmbeddingStore`]
//! contract (a cache failure must never fail a search):
//!
//! * `get` reads shards in set order and returns the first hit.
//!   Replication is asynchronous, so replicas may lag; any one
//!   hit is authoritative because the value is a pure function of
//!   the key (model id, model revision, normalized text).
//! * `put` writes every shard. The §3.1 cache already queues puts
//!   to a background writer, so the fan-out write never blocks a
//!   search; a shard that refuses the write is skipped and the
//!   entry simply lives in the remaining shards and the memory
//!   tier. Writes are refused by a read-only tier token (the
//!   CREATE/INSERT fails) and by read-only local-file transports
//!   — the offline oracle and replica homes are read-only by
//!   design, and a process that owns its shard files opens them
//!   read-write instead. Under a fully read-only transport set
//!   this tier silently degrades to memory-only — reads still
//!   work, they just never hit.
//! * The table is created lazily per shard (`CREATE TABLE IF NOT
//!   EXISTS`, once per store per shard, retried on the next call
//!   after a failure).

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use super::ShardSet;
use crate::embed_cache::SharedEmbeddingStore;
use crate::types::{Stmt, Value};

const TABLE_DDL: &str = "CREATE TABLE IF NOT EXISTS query_embedding_cache \
    (key BLOB PRIMARY KEY, vector BLOB NOT NULL, created_unix INTEGER NOT NULL)";

fn vector_to_blob(v: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * 4);
    for x in v {
        out.extend_from_slice(&x.to_le_bytes());
    }
    out
}

fn blob_to_vector(b: &[u8]) -> Option<Vec<f32>> {
    if b.is_empty() || !b.len().is_multiple_of(4) {
        return None;
    }
    Some(
        b.as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect(),
    )
}

/// The shared embedding-cache tier backed by the live shard set.
pub struct ShardEmbeddingStore {
    set: Arc<ShardSet>,
    /// Shards whose cache table this store has created (or found)
    /// successfully; a shard absent here is retried on next use.
    table_ready: Mutex<HashSet<String>>,
}

impl ShardEmbeddingStore {
    pub fn new(set: Arc<ShardSet>) -> ShardEmbeddingStore {
        ShardEmbeddingStore {
            set,
            table_ready: Mutex::new(HashSet::new()),
        }
    }

    fn ensure_table(&self, shard: &str) -> bool {
        if self
            .table_ready
            .lock()
            .map(|g| g.contains(shard))
            .unwrap_or(false)
        {
            return true;
        }
        let Some(t) = self.set.transport(shard) else {
            return false;
        };
        let ok = t.pipeline(&[Stmt::new(TABLE_DDL, vec![])]).is_ok();
        if ok && let Ok(mut g) = self.table_ready.lock() {
            g.insert(shard.to_string());
        }
        ok
    }
}

impl SharedEmbeddingStore for ShardEmbeddingStore {
    fn get(&self, key: &[u8; 32]) -> Option<Vec<f32>> {
        let stmt = Stmt::new(
            "SELECT vector FROM query_embedding_cache WHERE key = ?",
            vec![Value::Blob(key.to_vec())],
        );
        for shard in self.set.shards() {
            if !self.ensure_table(&shard.name) {
                continue;
            }
            let Some(t) = self.set.transport(&shard.name) else {
                continue;
            };
            let Ok(batches) = t.pipeline(std::slice::from_ref(&stmt)) else {
                continue;
            };
            let Some(row) = batches
                .into_iter()
                .next()
                .and_then(|rows| rows.into_iter().next())
            else {
                continue;
            };
            if let Some(Value::Blob(raw)) = row.get("vector")
                && let Some(v) = blob_to_vector(raw)
            {
                return Some(v);
            }
        }
        None
    }

    fn put(&self, key: &[u8; 32], vector: &[f32]) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let stmt = Stmt::new(
            "INSERT OR REPLACE INTO query_embedding_cache (key, vector, created_unix) \
             VALUES (?, ?, ?)",
            vec![
                Value::Blob(key.to_vec()),
                Value::Blob(vector_to_blob(vector)),
                Value::Integer(now),
            ],
        );
        for shard in self.set.shards() {
            if !self.ensure_table(&shard.name) {
                continue;
            }
            if let Some(t) = self.set.transport(&shard.name) {
                let _ = t.pipeline(std::slice::from_ref(&stmt));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A blob that is not a whole number of f32s is a miss, never a
    /// panic or a truncated vector. (The store round-trip against
    /// real shard files is covered by the integration tests in
    /// `tests/shards.rs`.)
    #[test]
    fn malformed_blob_is_a_miss() {
        assert!(blob_to_vector(&[1, 2, 3]).is_none());
        assert!(blob_to_vector(&[]).is_none());
        assert_eq!(blob_to_vector(&0.5f32.to_le_bytes()), Some(vec![0.5]));
    }
}
