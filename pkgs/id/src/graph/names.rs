//! Signed local names. The SQLite index narrows candidates but never establishes trust.
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use ed25519_dalek::SigningKey;
use rusqlite::params;
use serde_json::{Value, json};

use id_core::cap_area::{Area, AreaPoint, TimeRange};
use id_core::hex::hex_encode;
use id_core::portable_graph::{
    canonical,
    names::{self, Binding},
};

use super::{GraphStore, storage::read_object};

fn lookup_sql(exact: bool) -> String {
    let predicate = if exact { "= ?1" } else { "BETWEEN ?1 AND ?2" };
    format!(
        "SELECT id,descriptor FROM objects
             WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='property'
             AND json_extract(CAST(descriptor AS TEXT), '$.key') GLOB 'id.name.v1.*'
             AND json_extract(CAST(descriptor AS TEXT), '$.key') {predicate}"
    )
}

fn parts(path: &str) -> Vec<String> {
    path.split('/').map(str::to_owned).collect()
}

impl GraphStore {
    /// Project verified maximum-generation heads in an owner's area. Resolve
    /// the generation *before* applying the time interval to prevent rollback.
    pub fn names(
        &self,
        owner: &str,
        name: Option<&str>,
        prefix: Option<&str>,
        since: Option<i64>,
        before: Option<i64>,
    ) -> Result<Vec<Binding>> {
        ensure!(
            name.is_none() || prefix.is_none(),
            "choose a name or a component prefix"
        );
        ensure!(
            since.zip(before).is_none_or(|(a, b)| a < b),
            "empty time range"
        );
        let path_prefix = match prefix {
            Some(path) => {
                names::key(owner, path)?;
                parts(path)
            }
            None => Vec::new(),
        };
        let area = Area {
            namespace: owner.to_owned(),
            path_prefix,
            time: TimeRange {
                start: since,
                end: before,
            },
        };
        let mut stmt = self.db.prepare_cached(&lookup_sql(name.is_some()))?;
        let mut rows = if let Some(path) = name {
            stmt.query([names::key(owner, path)?])?
        } else {
            let start = names::prefix(owner)?;
            stmt.query(params![start, format!("{start}g")])?
        };
        let mut heads = BTreeMap::<String, Vec<Binding>>::new();
        let mut remaining = 16384usize;
        while let Some(row) = rows.next()? {
            remaining = remaining
                .checked_sub(1)
                .context("namespace candidate limit exceeded")?;
            let id: String = row.get(0)?;
            let obj = read_object(&id, row.get_ref(1)?.as_blob()?)?;
            let Ok(binding) = names::verify(&obj) else {
                continue;
            };
            if binding.owner != owner || name.is_some_and(|s| s != binding.path) {
                continue;
            }
            let entries = heads.entry(binding.path.clone()).or_default();
            if let Some(last) = entries.first() {
                if last.generation > binding.generation {
                    continue;
                }
                if last.generation < binding.generation {
                    entries.clear();
                }
            }
            entries.push(binding);
        }
        let mut result = Vec::new();
        for mut values in heads.into_values() {
            values.sort_unstable_by(|a, b| a.id.cmp(&b.id));
            for binding in values {
                if area.includes(&AreaPoint {
                    namespace: binding.owner.clone(),
                    path: parts(&binding.path),
                    time: binding.issued,
                }) {
                    result.push(binding);
                }
            }
        }
        Ok(result)
    }

    /// Use the first owner who has any verified answer. A conflict never
    /// falls through to a different owner and is never silently resolved.
    pub fn resolve(&self, path: &str, owners: &[String]) -> Result<Value> {
        ensure!(
            (1..=32).contains(&owners.len()),
            "choose one to 32 namespace owners"
        );
        for owner in owners {
            names::key(owner, path)?;
        }
        for owner in owners {
            let heads = self.names(owner, Some(path), None, None, None)?;
            if !heads.is_empty() {
                let status = if heads.len() == 1 {
                    "resolved"
                } else {
                    "conflict"
                };
                return Ok(json!({"status":status,"owner":owner,"heads":heads}));
            }
        }
        Ok(json!({"status":"missing","heads":[]}))
    }

    /// Advance one local generation inside a SQLite transaction. Replace a
    /// known fork only when the caller confirms the exact set of heads.
    pub fn bind_name(
        &mut self,
        signer: &SigningKey,
        path: &str,
        target: &str,
        replace: &[String],
        now: i64,
    ) -> Result<Binding> {
        let owner = hex_encode(&signer.verifying_key().to_bytes());
        let tx = self.db.unchecked_transaction()?;
        self.get(target)?;
        let heads = self.names(&owner, Some(path), None, None, None)?;
        let current: BTreeSet<_> = heads.iter().map(|h| h.id.as_str()).collect();
        if current.len() > 1 || !replace.is_empty() {
            ensure!(
                current.len() == replace.len()
                    && current == replace.iter().map(String::as_str).collect(),
                "name changed or conflicted, resolve it and pass --replace for each current head"
            );
        }
        let next = heads.first().map_or(1, |b| b.generation + 1);
        let obj = names::issue(signer, path, target, next, now)?;
        let binding = names::verify(&obj)?;
        tx.execute(
            "INSERT INTO objects(id,descriptor) VALUES(?1,?2)",
            params![binding.id, canonical(&obj)?],
        )?;
        tx.commit()?;
        Ok(binding)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use id_core::portable_graph::{cid, file};

    #[test]
    fn test_signed_lookup_uses_index() -> Result<()> {
        // Oracle: SQLite must use an index search, not scan all descriptors.
        let root = tempfile::tempdir()?;
        let db = GraphStore::open(root.path(), 0)?;
        let name = names::key(&"12".repeat(32), "chat")?;
        for exact in [true, false] {
            let explain = format!("EXPLAIN QUERY PLAN {}", lookup_sql(exact));
            let mut stmt = db.db.prepare(&explain)?;
            let args = if exact {
                vec![&name]
            } else {
                vec![&name, &name]
            };
            let detail: String = stmt.query_row(rusqlite::params_from_iter(args), |r| r.get(3))?;
            assert!(
                detail.contains("SEARCH") && detail.contains("graph_name_key"),
                "{detail}"
            );
            assert!(!exact || detail.contains("=?"), "{detail}");
        }
        Ok(())
    }

    #[test]
    fn test_area_conflict_and_confirmed_replacement() -> Result<()> {
        // Oracle: a generation-2 fork is never resolved by timestamps. An
        // older claim cannot reappear just because its successor is outside the interval.
        let dir = tempfile::tempdir()?;
        let mut db = GraphStore::open(dir.path(), 0)?;
        let key = SigningKey::from_bytes(&[21; 32]);
        let a = db.insert(file(&cid(b"a"), 1, "a", &[], "text")?)?;
        let b = db.insert(file(&cid(b"b"), 1, "b", &[], "text")?)?;
        let path = "apps/chat";
        let old = db.bind_name(&key, path, &a, &[], 10)?;
        let owner = old.owner;
        let x = db.bind_name(&key, path, &b, &[], 20)?;
        let y = db.insert(names::issue(&key, path, &a, 2, 21)?)?;
        db.bind_name(&key, "apps2/chat", &b, &[], 10)?;
        assert_eq!(
            db.names(&owner, None, Some("apps"), Some(20), Some(21))?,
            [x.clone()]
        );
        assert!(
            db.names(&owner, None, Some("apps"), None, Some(20))?
                .is_empty()
        );
        assert_eq!(
            db.resolve(path, std::slice::from_ref(&owner))?["status"],
            "conflict"
        );
        assert!(db.bind_name(&key, path, &a, &[], 22).is_err());
        assert!(db.bind_name(&key, path, &a, &[old.id], 22).is_err());
        let z = db.bind_name(&key, path, &a, &[x.id, y], 22)?;
        assert_eq!(z.generation, 3);
        assert_eq!(db.names(&owner, Some(path), None, None, None)?, [z]);
        Ok(())
    }
}
