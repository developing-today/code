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

const MAX_CANDIDATES: usize = 16_384;
const NAME_PREDICATE: &str = "json_extract(CAST(descriptor AS TEXT), '$.kind')='property'
             AND json_extract(CAST(descriptor AS TEXT), '$.key') GLOB 'id.name.v1.*'";
// Match the guarded SQL expressions in graph_name_area exactly. Name
// assertions are ordinary string-valued properties, including on replicas.
const CLAIM_OWNER: &str = "CASE WHEN json_valid(json_extract(CAST(descriptor AS TEXT), '$.value'))
         THEN json_extract(json_extract(CAST(descriptor AS TEXT), '$.value'), '$.claim.owner') END";
const CLAIM_PATH: &str = "CASE WHEN json_valid(json_extract(CAST(descriptor AS TEXT), '$.value'))
         THEN json_extract(json_extract(CAST(descriptor AS TEXT), '$.value'), '$.claim.path') END";

fn lookup(
    owner: &str,
    name: Option<&str>,
    prefix: Option<&str>,
    after: Option<&str>,
) -> Result<(String, Vec<String>)> {
    if let Some(path) = name {
        return Ok((
            format!(
                "SELECT id,descriptor FROM objects WHERE {NAME_PREDICATE}
                     AND json_extract(CAST(descriptor AS TEXT), '$.key') = ?1"
            ),
            vec![names::key(owner, path)?],
        ));
    }
    names::prefix(owner)?;
    if let Some(cursor) = after {
        names::key(owner, cursor)?;
        ensure!(
            prefix.is_none_or(|p| cursor == p
                || cursor
                    .strip_prefix(p)
                    .is_some_and(|tail| tail.starts_with('/'))),
            "namespace cursor is outside the component prefix"
        );
    }
    let base = format!(
        "SELECT id,descriptor,{CLAIM_PATH} AS claimed_path FROM objects
                        WHERE {NAME_PREDICATE} AND {CLAIM_OWNER}=?1"
    );
    let mut args = vec![owner.to_owned()];
    let sql = match prefix {
        None => {
            args.push(after.unwrap_or_default().to_owned());
            format!("{base} AND {CLAIM_PATH}>?2")
        }
        Some(p) => {
            names::key(owner, p)?;
            // In SQLite BINARY order '/' immediately precedes '0'. Use
            // separate seeks for the exact path and its descendants to
            // skip unrelated siblings such as apps-old and apps2.
            let lower = after
                .filter(|s| *s != p)
                .map_or_else(|| format!("{p}/"), str::to_owned);
            args.extend([lower, format!("{p}0")]);
            let descendants = format!("{base} AND {CLAIM_PATH}>?2 AND {CLAIM_PATH}<?3");
            if after.is_none() {
                args.push(p.to_owned());
                // Equal lower/upper bounds preserve the index order in
                // SQLite's UNION ALL merge. Equality alone can trigger a
                // temporary sort of every revision of the exact prefix.
                format!("{base} AND {CLAIM_PATH}>=?4 AND {CLAIM_PATH}<=?4 UNION ALL {descendants}")
            } else {
                descendants
            }
        }
    };
    // Sort concurrent heads by ID after signature verification. SQLite
    // need only keep the revisions of each path contiguous here.
    Ok((format!("{sql} ORDER BY claimed_path"), args))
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
        let time = TimeRange {
            start: since,
            end: before,
        };
        Ok(self.read_names(owner, name, prefix, time, None)?.0)
    }

    /// Page by verified paths in binary order. A page includes every
    /// winning generation tie on its last path, subject to the time filter.
    /// The filter runs after pagination and generation selection. Follow
    /// `next` even on empty filtered pages. Each page has its own snapshot.
    pub fn names_page(
        &self,
        owner: &str,
        prefix: Option<&str>,
        since: Option<i64>,
        before: Option<i64>,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Value> {
        ensure!(
            (1..=1000).contains(&limit),
            "expected 1..1000 paths per page"
        );
        let time = TimeRange {
            start: since,
            end: before,
        };
        let (bindings, next) = self.read_names(owner, None, prefix, time, Some((after, limit)))?;
        Ok(json!({"bindings":bindings,"next":next}))
    }

    fn read_names(
        &self,
        owner: &str,
        name: Option<&str>,
        prefix: Option<&str>,
        time: TimeRange,
        page: Option<(Option<&str>, usize)>,
    ) -> Result<(Vec<Binding>, Option<String>)> {
        ensure!(
            name.is_none() || prefix.is_none(),
            "choose a name or a component prefix"
        );
        ensure!(
            time.start.zip(time.end).is_none_or(|(a, b)| a < b),
            "empty time range"
        );
        let (sql, args) = lookup(owner, name, prefix, page.and_then(|p| p.0))?;
        let area = Area {
            namespace: owner.to_owned(),
            path_prefix: prefix.map(parts).unwrap_or_default(),
            time,
        };
        let mut stmt = self.db.prepare_cached(&sql)?;
        let mut rows = stmt.query(rusqlite::params_from_iter(args))?;
        let mut heads = BTreeMap::<String, Vec<Binding>>::new();
        let mut remaining = MAX_CANDIDATES;
        let mut next = None;
        while let Some(row) = rows.next()? {
            // Do not put a SQL LIMIT on revisions: cutting a path in
            // half could hide a newer generation or a concurrent head.
            if let Some((_, limit)) = page
                && let Some((last, _)) = heads.last_key_value()
            {
                let same_path = row.get_ref(2)?.as_str().is_ok_and(|p| p == last.as_str());
                if !same_path && (heads.len() >= limit || remaining == 0) {
                    next = Some(last.clone());
                    break;
                }
                if same_path && remaining == 0 && heads.len() > 1 {
                    // Start this incomplete path over on the next page.
                    let _ = heads.pop_last();
                    next = heads.last_key_value().map(|(k, _)| k.clone());
                    break;
                }
            }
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
            if name.is_none() {
                ensure!(
                    row.get_ref(2)?.as_str()? == binding.path,
                    "inconsistent namespace path index"
                );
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
        Ok((result, next))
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
        // Oracle: the exact key and every component/owner seek must use
        // index searches. A page must never sort the entire namespace.
        let root = tempfile::tempdir()?;
        let db = GraphStore::open(root.path(), 0)?;
        let owner = "12".repeat(32);
        for (name, prefix, after) in [
            (Some("chat"), None, None),
            (None, None, None),
            (None, None, Some("chat")),
            (None, Some("apps"), None),
            (None, Some("apps"), Some("apps/chat")),
        ] {
            let (sql, args) = lookup(&owner, name, prefix, after)?;
            let explain = format!("EXPLAIN QUERY PLAN {sql}");
            let mut stmt = db.db.prepare(&explain)?;
            let detail = stmt
                .query_map(rusqlite::params_from_iter(args), |r| r.get(3))?
                .collect::<rusqlite::Result<Vec<String>>>()?
                .join(" ");
            let index = if name.is_some() {
                "graph_name_key"
            } else {
                "graph_name_area"
            };
            assert!(
                detail.contains("SEARCH")
                    && detail.contains(index)
                    && !detail.contains("SCAN objects"),
                "{detail}"
            );
            assert!(!detail.contains("TEMP B-TREE"), "{detail}");
        }
        Ok(())
    }

    #[test]
    fn test_prefix_pages_preserve_sets_and_cursor_order() -> Result<()> {
        // Oracle: exhaustive verified read and concatenated keyset pages
        // agree, even with a tied fork, another owner, a forged generation
        // and a time filter that excludes the entire first page.
        let dir = tempfile::tempdir()?;
        let mut db = GraphStore::open(dir.path(), 0)?;
        let signer = SigningKey::from_bytes(&[4; 32]);
        let other = SigningKey::from_bytes(&[6; 32]);
        let a = db.insert(file(&cid(b"a"), 1, "a", &[], "text")?)?;
        let b = db.insert(file(&cid(b"b"), 1, "b", &[], "text")?)?;
        let owner = db.bind_name(&signer, "apps", &a, &[], 10)?.owner;
        for path in [
            "apps2",
            "apps-unrelated",
            "apps/δ",
            "apps/chat/sub",
            "apps/chat",
        ] {
            db.bind_name(&signer, path, &a, &[], 30)?;
        }
        db.bind_name(&other, "apps/zz", &a, &[], 40)?;
        db.insert(names::issue(&signer, "apps/chat", &b, 1, 31)?)?;
        let mut forged = names::issue(&signer, "apps/chat", &a, 99, 40)?;
        forged["subject"] = json!(b);
        db.insert(forged)?;
        let key = names::key(&owner, "apps/chat")?;
        for bad in [json!("not nested JSON"), json!(true), json!(7)] {
            db.insert(id_core::portable_graph::property(&a, &key, &bad)?)?;
        }
        let complete = db.names(&owner, None, Some("apps"), None, None)?;
        assert_eq!(
            complete.iter().map(|b| b.path.as_str()).collect::<Vec<_>>(),
            ["apps", "apps/chat", "apps/chat", "apps/chat/sub", "apps/δ"]
        );
        assert!(complete.iter().all(|b| b.generation == 1));
        let mut all = Vec::new();
        let mut after = None;
        for (expected_len, path) in [
            (1, Some("apps")),
            (2, Some("apps/chat")),
            (1, Some("apps/chat/sub")),
            (1, None),
        ] {
            let page = db.names_page(&owner, Some("apps"), None, None, after, 1)?;
            let rows = page["bindings"].as_array().context("expected bindings")?;
            assert_eq!(rows.len(), expected_len);
            assert_eq!(page["next"], json!(path));
            all.extend(rows.iter().cloned());
            after = path;
        }
        assert_eq!(json!(all), json!(complete));
        assert_eq!(
            db.names_page(&owner, Some("apps"), Some(20), None, None, 1)?,
            json!({"bindings":[],"next":"apps"})
        );
        assert!(
            db.names_page(&owner, Some("apps"), None, None, Some("apps2"), 1)
                .is_err()
        );
        assert!(db.names_page(&owner, None, None, None, None, 0).is_err());
        assert!(db.names_page(&owner, None, None, None, None, 1001).is_err());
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
