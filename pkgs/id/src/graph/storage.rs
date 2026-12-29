//! SQLite descriptors and local storage of verified raw content.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::Value;
use tempfile::{NamedTempFile, TempPath};

use id_core::json_unique::parse_json_without_duplicate_keys;
use id_core::portable_graph::{
    MAX_PAYLOAD, Objects, PREFIX, canonical, digest, file, inventory, plan::Plan, validate,
};

const MAX_INLINE: u64 = 1 << 20;
const MAX_READ: usize = 64 << 20;

const RELATION_IDS: &str = "SELECT id FROM objects
    WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link'
    AND json_extract(CAST(descriptor AS TEXT), '$.relation')=?1";

// For a single unbound hop every edge in the selected direction is
// guaranteed to produce a row before the reverse traversal starts. The
// first k IDs per store therefore contain the union's first k distinct
// edges even with overlap. Recheck their closure in the pure evaluator.
fn page(request: &Value) -> Option<(&str, i64, i64)> {
    if request["match"].as_array()?.len() != 1
        || request.get("filter").is_some()
        || request
            .get("view")
            .is_some_and(|v| !super::query::streamable(v))
        || request["match"][0]["from"] == request["match"][0]["to"]
        || request["bind"].as_object().is_some_and(|m| !m.is_empty())
        || request["where"].as_array().is_some_and(|m| !m.is_empty())
    {
        return None;
    }
    let hop = &request["match"][0];
    let shared = match hop["direction"].as_str() {
        Some("either") => -1,
        Some("undirected") => 1,
        _ => 0,
    };
    Some((
        hop["relation"].as_str()?,
        shared,
        request["limit"].as_i64().unwrap_or(100),
    ))
}

const RELATION_PAGE: &str = "SELECT id FROM objects
    WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link'
    AND json_extract(CAST(descriptor AS TEXT), '$.relation')=?1
    AND (?2=-1 OR COALESCE(json_extract(CAST(descriptor AS TEXT), '$.undirected'),0)=?2)
    ORDER BY id LIMIT ?3";

// An exact node identity implies one deterministic file ID. Treat malformed
// names as ordinary predicates rather than changing the query parser.
fn scan_point(request: &Value, namespace: Option<&str>) -> Option<String> {
    let predicates = request["where"].as_array()?;
    let value = |key: &str| {
        predicates
            .iter()
            .find(|p| p["key"] == key)
            .and_then(|p| p["value"].as_str())
    };
    if let Some(id) = value("id") {
        return Some(id.to_owned());
    }
    let (descriptor, _) = super::plan::node(namespace?, value("nodeName")?).ok()?;
    validate(&descriptor).ok()
}

const NAMESPACE_PAGE: &str = "SELECT id,descriptor FROM objects
    WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='file'
    AND json_extract(CAST(descriptor AS TEXT), '$.sources[0]') GLOB 'id.graph.node.v1/*'
    AND json_extract(CAST(descriptor AS TEXT), '$.sources[0]')=?1
    ORDER BY id LIMIT 100001";

/// Push a validated, closed candidate set into the union. Shared objects cost
/// one slot regardless of the number of collections that contain them.
fn extend_scope(scope: &mut Objects, remaining: &mut usize, candidates: Objects) -> Result<()> {
    for (id, descriptor) in candidates {
        if !scope.contains_key(&id) {
            ensure!(scope.len() < 100_000, "query scope exceeds 100000 objects");
            *remaining = remaining
                .checked_sub(canonical(&descriptor)?.len())
                .context("query scope exceeds 64 MiB")?;
            scope.insert(id, descriptor);
        }
    }
    Ok(())
}

/// Native host handle. The caller chooses a private collection per authorization scope.
#[derive(Debug)]
pub struct GraphStore {
    pub(super) db: Connection,
    pub(super) bucket: PathBuf,
    inline: u64,
}

pub(super) fn read_object(id: &str, bytes: &[u8]) -> Result<Value> {
    let value = parse_json_without_duplicate_keys(std::str::from_utf8(bytes)?)?;
    ensure!(validate(&value)? == id, "descriptor digest mismatch");
    Ok(value)
}

fn transfer(input: &mut dyn Read, output: &mut dyn Write, size: u64) -> Result<String> {
    ensure!(size <= MAX_PAYLOAD, "payload too large");
    let mut remaining = size;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = [0u8; 65536];
    while remaining > 0 {
        let n = usize::try_from(remaining.min(65536))?;
        input.read_exact(&mut buffer[..n])?;
        hasher.update(&buffer[..n]);
        output.write_all(&buffer[..n])?;
        remaining -= n as u64;
    }
    Ok(format!("{PREFIX}{}", hasher.finalize().to_hex()))
}

fn regular(path: &Path) -> Result<File> {
    ensure!(
        fs::symlink_metadata(path)?.is_file(),
        "expected regular file"
    );
    Ok(File::open(path)?)
}

impl GraphStore {
    /// Open an existing additional collection without creating or migrating it.
    pub fn open_read_only(root: &Path) -> Result<Self> {
        let db = Connection::open_with_flags(
            root.join("graph.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        Ok(Self {
            db,
            bucket: root.join("blobs"),
            inline: 0,
        })
    }
    /// Open the same database, indexes and bucket layout as graph.py.
    pub fn open(root: &Path, inline: u64) -> Result<Self> {
        ensure!(
            inline <= MAX_INLINE && !root.as_os_str().is_empty(),
            "bad graph configuration"
        );
        let bucket = root.join("blobs");
        let mut dirs = fs::DirBuilder::new();
        dirs.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dirs.mode(0o700);
        }
        dirs.create(&bucket)?;
        ensure!(
            fs::symlink_metadata(&bucket)?.is_dir(),
            "expected graph bucket directory"
        );
        let db = Connection::open(root.join("graph.sqlite3"))?;
        db.execute_batch(include_str!("schema.sql"))?;
        Ok(Self { db, bucket, inline })
    }

    /// Read a single descriptor by its canonical ID.
    pub fn get(&self, id: &str) -> Result<Value> {
        digest(id)?;
        let raw: Vec<u8> = self
            .db
            .prepare_cached("SELECT descriptor FROM objects WHERE id=?1")?
            .query_row([id], |r| r.get(0))
            .context("unknown graph ID")?;
        read_object(id, &raw)
    }

    /// Take a bounded, validated snapshot for a pure app or query.
    pub fn snapshot(&self) -> Result<Objects> {
        let mut statement = self
            .db
            .prepare("SELECT id,descriptor FROM objects ORDER BY id")?;
        let mut rows = statement.query([])?;
        let mut objects = Objects::new();
        let mut left = MAX_READ;
        while let Some(row) = rows.next()? {
            ensure!(objects.len() < 100_000, "snapshot exceeds 100000 objects");
            let id: String = row.get(0)?;
            let bytes = row.get_ref(1)?.as_blob()?;
            left = left
                .checked_sub(bytes.len())
                .context("snapshot exceeds 64 MiB")?;
            let obj = read_object(&id, bytes)?;
            objects.insert(id, obj);
        }
        inventory(&objects)?;
        Ok(objects)
    }

    /// Return a closed set of local candidates for a validated query. For
    /// exact relations this contains the matching relation families, their
    /// dependencies and assertions for predicate keys. Wildcards retain the
    /// full snapshot bounds. Candidates may be private, nonmatching records.
    /// Never send this intermediate set as a result or access grant.
    pub fn query_scope(&self, request: &Value) -> Result<Objects> {
        let _ = super::query::neighborhood(request)?;
        let scope = Self::candidates(&[self], request, false)?;
        inventory(&scope)?;
        Ok(scope)
    }

    /// Evaluate a query once over the union of up to eight explicitly
    /// authorized local collections. A trail may span multiple stores. The
    /// caller must be allowed to correlate descriptors across all of them.
    pub fn query_union(stores: &[&Self], request: &Value) -> Result<Value> {
        ensure!(
            (1..=8).contains(&stores.len()),
            "expected one to eight collections"
        );
        if let [store] = stores {
            return store.query(request);
        }
        Self::evaluate(stores, request)
    }

    // The first k distinct IDs across stores must occur in their local first
    // k. Only verified nodes count: an ordinary file can copy a source label.
    // Node descriptors are files, so they already form a closed set.
    fn namespace_page(&self, namespace: &str, limit: usize) -> Result<Objects> {
        let mut stmt = self.db.prepare_cached(NAMESPACE_PAGE)?;
        let mut rows = stmt.query([format!("id.graph.node.v1/{namespace}")])?;
        let mut nodes = Objects::new();
        let mut remaining = MAX_READ;
        let mut inspected = 0;
        while nodes.len() < limit {
            let Some(row) = rows.next()? else {
                break;
            };
            inspected += 1;
            ensure!(
                inspected <= 100_000,
                "descriptor scan exceeds 100000 objects"
            );
            let id: String = row.get(0)?;
            let bytes = row.get_ref(1)?.as_blob()?;
            remaining = remaining
                .checked_sub(bytes.len())
                .context("selection exceeds 64 MiB")?;
            let obj = read_object(&id, bytes)?;
            if super::plan::node_namespace(&obj) == Some(namespace) {
                nodes.insert(id, obj);
            }
        }
        Ok(nodes)
    }

    // Only called after the same request has passed the pure query parser.
    fn candidates(stores: &[&Self], request: &Value, allow_page: bool) -> Result<Objects> {
        let relations = request["match"]
            .as_array()
            .context("expected graph hops")?
            .iter()
            .map(|hop| hop["relation"].as_str())
            .collect::<Option<BTreeSet<_>>>();
        let mut scope = Objects::new();
        let mut remaining = MAX_READ;
        let scan = request["scan"].as_str();
        let anchor = scan.and_then(|v| request["bind"][v].as_str());
        let namespace = request["where"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["key"] == "nodeNamespace")
            .and_then(|p| p["value"].as_str());
        let point = if allow_page && scan.is_some() && anchor.is_none() {
            scan_point(request, namespace)
        } else {
            None
        };
        let anchor = anchor.or(point.as_deref());
        let simple_scan = allow_page
            && scan.is_some()
            && request.get("view").is_none_or(super::query::streamable)
            && request.get("filter").is_none()
            && request["where"]
                .as_array()
                .is_none_or(|predicates| predicates.iter().all(|p| p["key"] == "nodeNamespace"));
        // A restricted descriptor scan can use an ID or a node namespace.
        // Unrestricted scans share the same explicit bounds as wildcard hops.
        let indexed_scan =
            scan.is_some() && (anchor.is_some() || namespace.is_some() || simple_scan);
        let Some(relations) = relations.filter(|_| scan.is_none() || indexed_scan) else {
            if let [store] = stores {
                return store.snapshot();
            }
            for store in stores {
                extend_scope(&mut scope, &mut remaining, store.snapshot()?)?;
            }
            return Ok(scope);
        };
        for store in stores {
            if allow_page && let Some((relation, kind, limit)) = page(request) {
                let mut stmt = store.db.prepare_cached(RELATION_PAGE)?;
                let ids = stmt
                    .query_map(params![relation, kind, limit], |r| r.get(0))?
                    .collect::<rusqlite::Result<Vec<String>>>()?;
                if !ids.is_empty() {
                    extend_scope(
                        &mut scope,
                        &mut remaining,
                        store.dependencies(&ids, false, false, &[])?,
                    )?;
                }
                continue;
            }
            if indexed_scan {
                let (sql, param) = if let Some(id) = anchor {
                    ("SELECT id FROM objects WHERE id=?1", id.to_owned())
                } else if let Some(ns) = namespace {
                    if simple_scan {
                        let limit = usize::try_from(request["limit"].as_u64().unwrap_or(100))?;
                        let nodes = store.namespace_page(ns, limit)?;
                        extend_scope(&mut scope, &mut remaining, nodes)?;
                        continue;
                    }
                    ("SELECT id FROM objects WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='file'
                        AND json_extract(CAST(descriptor AS TEXT), '$.sources[0]') GLOB 'id.graph.node.v1/*'
                        AND json_extract(CAST(descriptor AS TEXT), '$.sources[0]')=?1 LIMIT 100001",format!("id.graph.node.v1/{ns}"))
                } else {
                    (
                        "SELECT id FROM objects ORDER BY id LIMIT ?1",
                        request["limit"].as_u64().unwrap_or(100).to_string(),
                    )
                };
                let mut stmt = store.db.prepare_cached(sql)?;
                let ids = stmt
                    .query_map([param], |r| r.get(0))?
                    .collect::<rusqlite::Result<Vec<String>>>()?;
                ensure!(
                    ids.len() <= 100_000,
                    "descriptor scan exceeds 100000 objects"
                );
                if !ids.is_empty() {
                    extend_scope(
                        &mut scope,
                        &mut remaining,
                        store.dependencies(&ids, false, false, &[])?,
                    )?;
                }
                continue;
            }
            let mut stmt = store.db.prepare_cached(RELATION_IDS)?;
            let mut roots = Vec::new();
            for relation in &relations {
                let mut rows = stmt.query([*relation])?;
                while let Some(row) = rows.next()? {
                    ensure!(roots.len() < 100_000, "relation query work limit");
                    roots.push(row.get::<_, String>(0)?);
                }
            }
            if !roots.is_empty() {
                let objects = store.dependencies(&roots, false, false, &[])?;
                extend_scope(&mut scope, &mut remaining, objects)?;
            }
        }
        Self::with_assertions(stores, request, scope, remaining)
    }

    fn with_assertions(
        stores: &[&Self],
        request: &Value,
        mut scope: Objects,
        mut remaining: usize,
    ) -> Result<Objects> {
        // Join assertions after collecting all edges. A third store may
        // hold the only assertion about a node shared by the first two.
        let keys = super::query::property_keys(request)?;
        if !keys.is_empty() && !scope.is_empty() {
            let subjects: Vec<_> = scope.keys().cloned().collect();
            // Only the number of validated predicate and projection
            // keys enters the SQL text. All values are bound.
            let marks = std::iter::repeat_n("?", keys.len())
                .collect::<Vec<_>>()
                .join(",");
            let sql = format!(
                "SELECT id,descriptor FROM objects
                 WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='property'
                 AND json_extract(CAST(descriptor AS TEXT), '$.subject')=?
                 AND json_extract(CAST(descriptor AS TEXT), '$.key') IN ({marks})"
            );
            for store in stores {
                let mut stmt = store.db.prepare_cached(&sql)?;
                for subject in &subjects {
                    let params =
                        std::iter::once(subject.as_str()).chain(keys.iter().map(String::as_str));
                    let mut rows = stmt.query(rusqlite::params_from_iter(params))?;
                    while let Some(row) = rows.next()? {
                        let id: String = row.get(0)?;
                        if !scope.contains_key(&id) {
                            ensure!(scope.len() < 100_000, "query scope exceeds 100000 objects");
                            let bytes = row.get_ref(1)?.as_blob()?;
                            remaining = remaining
                                .checked_sub(bytes.len())
                                .context("query scope exceeds 64 MiB")?;
                            let obj = read_object(&id, bytes)?;
                            scope.insert(id, obj);
                        }
                    }
                }
            }
        }
        Ok(scope)
    }

    /// Query a bounded snapshot without changing it.
    pub fn query(&self, request: &Value) -> Result<Value> {
        Self::evaluate(&[self], request)
    }

    fn evaluate(stores: &[&Self], request: &Value) -> Result<Value> {
        let Some(scope) = super::query::neighborhood(request)?.filter(|s| s.hops > 0) else {
            return super::query::query(&Self::candidates(stores, request, true)?, request);
        };
        // Every matched edge must belong to one of the named relations,
        // unless the pattern has a wildcard. Bind all names and reuse the
        // same parameter slots for both endpoint seeks and the link ID.
        let relations = request["match"]
            .as_array()
            .context("expected graph hops")?
            .iter()
            .map(|hop| hop["relation"].as_str())
            .collect::<Option<BTreeSet<_>>>()
            .unwrap_or_default();
        let filter = if relations.is_empty() {
            String::new()
        } else {
            let slots = (2..=relations.len() + 1)
                .map(|i| format!("?{i}"))
                .collect::<Vec<_>>()
                .join(",");
            format!(" AND json_extract(CAST(descriptor AS TEXT), '$.relation') IN ({slots})")
        };
        let select = "SELECT id, json_extract(CAST(descriptor AS TEXT), '$.from'),
                        json_extract(CAST(descriptor AS TEXT), '$.to') FROM objects";
        let link = "WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link'";
        let sql = format!(
            "{select} {link} AND id=?1{filter}
             UNION ALL
             {select} INDEXED BY graph_from {link}
             AND json_extract(CAST(descriptor AS TEXT), '$.from')=?1{filter}
             UNION ALL
             {select} INDEXED BY graph_to {link}
             AND json_extract(CAST(descriptor AS TEXT), '$.to')=?1{filter}"
        );
        // Expand one frontier across every authorized store per hop. A
        // later hop or a property can exist only in a different store.
        let mut queries = stores
            .iter()
            .map(|s| s.db.prepare(&sql))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut roots = vec![Vec::new(); stores.len()];
        let mut seen = BTreeSet::new();
        let mut edges = BTreeSet::new();
        let mut frontier = vec![scope.anchor];
        let mut visits = 0;
        for _ in 0..scope.hops {
            let mut next = Vec::new();
            for id in frontier {
                if !seen.insert(id.clone()) {
                    continue;
                }
                for (incident, local) in queries.iter_mut().zip(&mut roots) {
                    let params = std::iter::once(id.as_str()).chain(relations.iter().copied());
                    let mut rows = incident.query(rusqlite::params_from_iter(params))?;
                    while let Some(row) = rows.next()? {
                        visits += 1;
                        ensure!(visits <= 100_000, "graph neighborhood work limit");
                        let edge: String = row.get(0)?;
                        if edges.insert(edge.clone()) {
                            local.push(edge.clone());
                            // Link IDs are first-class endpoints too.
                            next.extend([edge, row.get(1)?, row.get(2)?]);
                        }
                    }
                }
            }
            frontier = next;
            if frontier.is_empty() {
                break;
            }
        }
        let mut objects = Objects::new();
        let mut remaining = MAX_READ;
        for (store, ids) in stores.iter().zip(roots) {
            if !ids.is_empty() {
                extend_scope(
                    &mut objects,
                    &mut remaining,
                    store.dependencies(&ids, false, false, &[])?,
                )?;
            }
        }
        let objects = Self::with_assertions(stores, request, objects, remaining)?;
        super::query::query(&objects, request)
    }

    /// Inspect one ID and all its direct assertions in key and ID order.
    pub fn show(&self, id: &str) -> Result<Value> {
        let mut obj = self.get(id)?;
        let mut statement = self.db.prepare(
            "SELECT id,descriptor FROM objects WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='property'
             AND json_extract(CAST(descriptor AS TEXT), '$.subject')=?1
             ORDER BY json_extract(CAST(descriptor AS TEXT), '$.key'),id",
        )?;
        let mut rows = statement.query([id])?;
        let mut properties = Vec::new();
        let mut left = MAX_READ;
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            let bytes = row.get_ref(1)?.as_blob()?;
            left = left
                .checked_sub(bytes.len())
                .context("assertions exceed 64 MiB")?;
            let mut assertion = read_object(&key, bytes)?;
            assertion["id"] = Value::String(key);
            properties.push(assertion);
        }
        obj["id"] = Value::String(id.to_owned());
        obj["properties"] = Value::Array(properties);
        Ok(obj)
    }

    /// Follow indexed dependencies without materializing unrelated objects.
    pub fn select(
        &self,
        roots: &[String],
        aliases: bool,
        properties: bool,
        keys: &[String],
    ) -> Result<Objects> {
        ensure!((1..=50_000).contains(&roots.len()), "expected selected IDs");
        ensure!(
            keys.len() <= 32 && (!properties || keys.is_empty()),
            "bad property policy"
        );
        let objects = self.dependencies(roots, aliases, properties, keys)?;
        // The same pure selection rules are the final authority on what leaves.
        super::query::select(&objects, roots, aliases, properties, keys)
    }

    fn dependencies(
        &self,
        roots: &[String],
        aliases: bool,
        properties: bool,
        keys: &[String],
    ) -> Result<Objects> {
        let mut queue: VecDeque<_> = roots.iter().cloned().collect();
        let mut seen = BTreeSet::new();
        let mut objects = Objects::new();
        let mut left = MAX_READ;
        let mut visits = 0;
        let mut hashes = self.db.prepare(
            "SELECT id FROM objects WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='file'
             AND json_extract(CAST(descriptor AS TEXT), '$.hash')=?1",
        )?;
        let mut assertions = self.db.prepare(
            "SELECT id,descriptor FROM objects WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='property'
             AND json_extract(CAST(descriptor AS TEXT), '$.subject')=?1",
        )?;
        while let Some(id) = queue.pop_front() {
            if objects.contains_key(&id) {
                continue;
            }
            let obj = self.get(&id)?;
            visits += 1;
            ensure!(visits <= 100_000, "selection visit limit");
            left = left
                .checked_sub(canonical(&obj)?.len())
                .context("selection exceeds 64 MiB")?;
            for key in ["from", "to", "subject"] {
                if let Some(target) = obj[key].as_str() {
                    queue.push_back(target.to_owned());
                }
            }
            if aliases
                && let Some(hash) = obj["hash"].as_str()
                && seen.insert(hash.to_owned())
            {
                for result in hashes.query_map([hash], |row| row.get::<_, String>(0))? {
                    queue.push_back(result?);
                    ensure!(queue.len() <= 100_000, "too many pending descriptors");
                }
            }
            if properties || !keys.is_empty() {
                let mut rows = assertions.query([&id])?;
                while let Some(row) = rows.next()? {
                    visits += 1;
                    ensure!(visits <= 100_000, "selection visit limit");
                    let key: String = row.get(0)?;
                    let raw = row.get_ref(1)?.as_blob()?;
                    left = left
                        .checked_sub(raw.len())
                        .context("selection exceeds 64 MiB")?;
                    let assertion = read_object(&key, raw)?;
                    if properties || keys.iter().any(|name| assertion["key"] == name.as_str()) {
                        queue.push_back(key);
                    }
                }
            }
            objects.insert(id, obj);
        }
        Ok(objects)
    }

    /// Commit one app proposal atomically, returning an ID for each operation.
    pub fn apply(&mut self, plan: &Plan) -> Result<Vec<String>> {
        let (writes, ids) = plan.build()?;
        let mut staged = BTreeMap::new();
        for payload in plan.payloads() {
            let bytes = payload?;
            let (hash, tmp) = self.stage(
                &mut io::Cursor::new(bytes.as_ref()),
                bytes.len() as u64,
                None,
            )?;
            staged.insert(hash, tmp.into_temp_path());
        }
        self.merge(&writes, staged)?;
        Ok(ids)
    }

    /// Commit one portable descriptor, with all dependencies already present.
    pub fn insert(&mut self, object: Value) -> Result<String> {
        let id = validate(&object)?;
        self.merge(&Objects::from([(id.clone(), object)]), BTreeMap::new())?;
        Ok(id)
    }

    pub(super) fn stage(
        &self,
        src: &mut dyn Read,
        size: u64,
        expected: Option<&str>,
    ) -> Result<(String, NamedTempFile)> {
        let mut tmp = NamedTempFile::new_in(&self.bucket)?;
        let hash = transfer(src, &mut tmp, size)?;
        ensure!(
            expected.is_none_or(|key| key == hash),
            "content digest mismatch"
        );
        Ok((hash, tmp))
    }

    /// Verify all incoming dependencies and sizes before changing the cache.
    pub(super) fn merge(
        &mut self,
        objects: &Objects,
        staged: BTreeMap<String, TempPath>,
    ) -> Result<()> {
        self.merge_at(objects, staged, None)
    }

    /// A local fork decision depends on a checked snapshot of this connection.
    /// Recheck after taking the writer lock, before writing any descriptor.
    pub(super) fn merge_at(
        &mut self,
        objects: &Objects,
        staged: BTreeMap<String, TempPath>,
        version: Option<i64>,
    ) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(expected) = version {
            let actual: i64 = tx.query_row("PRAGMA data_version", [], |row| row.get(0))?;
            ensure!(actual == expected, "graph changed, repeat the fork review");
        }
        // A pack can contain thousands of aliases of one payload. Check
        // existing descriptor sizes just once per hash, and use the batch
        // map to reject inconsistent sizes even before the first commit.
        {
            let mut sizes = BTreeMap::<&str, u64>::new();
            let mut external = BTreeSet::new();
            let mut lookup = tx.prepare_cached("SELECT descriptor FROM objects WHERE id=?1")?;
            let mut collision = tx.prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM objects
                 WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='file'
                 AND json_extract(CAST(descriptor AS TEXT), '$.hash')=?1
                 AND json_extract(CAST(descriptor AS TEXT), '$.size') != ?2)",
            )?;
            let mut insert =
                tx.prepare_cached("INSERT OR IGNORE INTO objects(id,descriptor) VALUES (?1,?2)")?;
            for (id, obj) in objects {
                ensure!(validate(obj)? == *id, "descriptor digest mismatch");
                for key in ["from", "to", "subject"] {
                    if let Some(target) = obj[key].as_str()
                        && !objects.contains_key(target)
                        && external.insert(target)
                    {
                        let raw: Vec<u8> = lookup
                            .query_row([target], |row| row.get(0))
                            .context("unresolved graph dependency")?;
                        read_object(target, &raw)?;
                    }
                }
                if let Some(hash) = obj["hash"].as_str() {
                    let size = obj["size"].as_u64().context("bad size")?;
                    if let Some(known) = sizes.insert(hash, size) {
                        ensure!(size == known, "inconsistent content sizes");
                    } else {
                        let conflict: bool = collision
                            .query_row(params![hash, i64::try_from(size)?], |row| row.get(0))?;
                        ensure!(!conflict, "inconsistent content sizes");
                    }
                }
                insert.execute(params![id, canonical(obj)?])?;
            }
        }
        for (hash, path) in staged {
            let data = if fs::metadata(&path)?.len() <= self.inline {
                Some(fs::read(&path)?)
            } else {
                path.persist(self.bucket.join(digest(&hash)?))?;
                None
            };
            tx.execute(
                "INSERT OR REPLACE INTO cache(hash,data) VALUES (?1,?2)",
                params![hash, data],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Import a local file under its content ID and attach an independent descriptor.
    pub fn add(
        &mut self,
        path: &Path,
        label: &str,
        sources: &[String],
        format: &str,
    ) -> Result<String> {
        let mut src = regular(path)?;
        let size = src.metadata()?.len();
        let (hash, tmp) = self.stage(&mut src, size, None)?;
        ensure!(src.read(&mut [0])? == 0, "input grew during read");
        let obj = file(&hash, size, label, sources, format)?;
        let id = validate(&obj)?;
        self.merge(
            &Objects::from([(id.clone(), obj)]),
            BTreeMap::from([(hash, tmp.into_temp_path())]),
        )?;
        Ok(id)
    }

    /// Fill an existing file reference without adding another descriptor.
    pub fn hydrate(&mut self, hash: &str, path: &Path) -> Result<()> {
        digest(hash)?;
        let size: i64 = self
            .db
            .query_row(
                "SELECT json_extract(CAST(descriptor AS TEXT), '$.size') FROM objects
             WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='file'
             AND json_extract(CAST(descriptor AS TEXT), '$.hash')=?1 LIMIT 1",
                [hash],
                |row| row.get(0),
            )
            .context("unknown content reference")?;
        let mut src = regular(path)?;
        let (_, tmp) = self.stage(&mut src, u64::try_from(size)?, Some(hash))?;
        ensure!(src.read(&mut [0])? == 0, "wrong content length");
        self.merge(
            &Objects::new(),
            BTreeMap::from([(hash.to_owned(), tmp.into_temp_path())]),
        )
    }

    /// Recover verified file bytes without replacing an existing output.
    pub fn export(&self, id: &str, path: &Path) -> Result<()> {
        let obj = self.get(id)?;
        let mut tmp = NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
        self.write_content(
            obj["hash"].as_str().context("expected file")?,
            obj["size"].as_u64().context("expected file size")?,
            &mut tmp,
        )?;
        tmp.persist_noclobber(path)?;
        Ok(())
    }

    pub(super) fn write_content(&self, hash: &str, size: u64, out: &mut dyn Write) -> Result<()> {
        let name = digest(hash)?;
        let cached: Option<Option<Vec<u8>>> = self
            .db
            .query_row("SELECT data FROM cache WHERE hash=?1", [hash], |row| {
                row.get(0)
            })
            .optional()?;
        let mut input: Box<dyn Read> = match cached.context("missing content")? {
            Some(bytes) => Box::new(io::Cursor::new(bytes)),
            None => Box::new(regular(&self.bucket.join(name))?),
        };
        let actual = transfer(&mut input, out, size)?;
        ensure!(
            actual == hash && input.read(&mut [0])? == 0,
            "corrupt content cache"
        );
        Ok(())
    }
}

#[cfg(test)]
mod scans;

#[cfg(test)]
mod tests {
    use super::*;
    use id_core::portable_graph::cid;

    #[test]
    fn test_indexed_relation_larger_than_snapshot_limit() -> Result<()> {
        // Oracle: the relational lookup uses the partial expression index.
        // The unrelated file count alone would exceed a full snapshot.
        let dir = tempfile::tempdir()?;
        let mut store = GraphStore::open(dir.path(), 0)?;
        let tx = store.db.transaction()?;
        {
            let mut stmt = tx.prepare("INSERT INTO objects(id,descriptor) VALUES(?1,?2)")?;
            let hash = cid(b"x");
            for n in 0..100_001 {
                // Canonical descriptor bytes, inserted in bulk so this tests
                // indexed reads rather than timing 100001 individual commits.
                let bytes = format!(
                    r#"{{"format":"bytes","hash":"{hash}","kind":"file","label":"{n}","size":1,"sources":[]}}"#
                );
                let id = cid(bytes.as_bytes());
                if n == 0 {
                    assert_eq!(
                        read_object(&id, bytes.as_bytes())?,
                        file(&hash, 1, "0", &[], "bytes")?
                    );
                }
                stmt.execute(params![id, bytes.as_bytes()])?;
            }
        }
        tx.commit()?;
        let a = store.insert(file(&cid(b"a"), 1, "A", &[], "bytes")?)?;
        let b = store.insert(file(&cid(b"b"), 1, "B", &[], "bytes")?)?;
        let link = store.insert(id_core::portable_graph::link(&a, "rare", &b, "", false)?)?;
        let explain = format!("EXPLAIN QUERY PLAN {RELATION_IDS}");
        let detail: String = store.db.query_row(&explain, ["rare"], |r| r.get(3))?;
        assert!(
            detail.contains("SEARCH") && detail.contains("graph_relation"),
            "{detail}"
        );
        let req = serde_json::json!({"match":[{"from":"x","edge":"e","to":"y","relation":"rare"}],"return":["e"]});
        assert_eq!(store.query_scope(&req)?.len(), 3);
        assert_eq!(store.query(&req)?, serde_json::json!([{"e":link}]));
        Ok(())
    }

    // Oracle: bounded SQLite pages and their deduplicated union must
    // produce the same first k matches as the pure full-snapshot model.
    fn compare_pages(flags: &[u8], limit: usize) -> Result<()> {
        use id_core::portable_graph::link;
        use serde_json::json;
        let dir = tempfile::tempdir()?;
        let mut left = GraphStore::open(&dir.path().join("a"), 0)?;
        let mut right = GraphStore::open(&dir.path().join("b"), 0)?;
        let mut ids = Vec::new();
        for label in ["a", "b"] {
            let obj = file(&cid(label.as_bytes()), 1, label, &[], "bytes")?;
            ids.push(left.insert(obj.clone())?);
            right.insert(obj)?;
        }
        for (i, &bits) in flags.iter().enumerate() {
            let from = &ids[usize::from(bits & 1)];
            let to = &ids[usize::from((bits >> 1) & 1)];
            let edge = link(
                from,
                if bits & 8 == 0 { "r" } else { "s" },
                to,
                &i.to_string(),
                bits & 4 != 0,
            )?;
            if bits & 16 == 0 {
                left.insert(edge.clone())?;
            }
            if bits & 16 != 0 || bits & 32 != 0 {
                right.insert(edge)?;
            }
        }
        let mut model = left.snapshot()?;
        model.extend(right.snapshot()?);
        for direction in ["out", "in", "either", "undirected"] {
            let req = json!({"match":[{"from":"x","edge":"e","to":"y","relation":"r","direction":direction}],
                "return":["x","e","y"],"limit":limit});
            let expected = super::super::query::query(&model, &req)?;
            ensure!(
                GraphStore::query_union(&[&left, &right], &req)? == expected,
                "page mismatch for {direction}"
            );
        }
        Ok(())
    }

    proptest::proptest! {
        #![proptest_config(proptest::test_runner::Config::with_cases(32))]
        #[test]
        fn test_union_page_model(flags in proptest::collection::vec(0u8..64,0..24),limit in 1usize..9){
            let result=compare_pages(&flags,limit);
            proptest::prop_assert!(result.is_ok(),"{:?}",result);
        }
    }

    #[test]
    fn test_ordered_relation_page() -> Result<()> {
        use id_core::portable_graph::link;
        use serde_json::json;
        // Oracle: a LIMIT on a single hot relation must stop in index
        // order even when a scan of the relation exceeds the work budget.
        let dir = tempfile::tempdir()?;
        let mut db = GraphStore::open(dir.path(), 0)?;
        let a = db.insert(file(&cid(b"a"), 1, "A", &[], "bytes")?)?;
        let b = db.insert(file(&cid(b"b"), 1, "B", &[], "bytes")?)?;
        let mut least = String::from("z");
        let tx = db.db.transaction()?;
        {
            let mut stmt = tx.prepare("INSERT INTO objects VALUES(?1,?2)")?;
            for i in 0..100_001 {
                let bytes = canonical(&link(&a, "popular", &b, &i.to_string(), false)?)?;
                let id = cid(&bytes);
                if id < least {
                    least = id.clone();
                }
                stmt.execute(params![id, bytes])?;
            }
        }
        tx.commit()?;
        let explain = format!("EXPLAIN QUERY PLAN {RELATION_PAGE}");
        let mut stmt = db.db.prepare(&explain)?;
        let details = stmt
            .query_map(params!["popular", 0, 1], |r| r.get(3))?
            .collect::<rusqlite::Result<Vec<String>>>()?
            .join(" ");
        assert!(
            details.contains("graph_relation_ordered") && !details.contains("TEMP B-TREE"),
            "{details}"
        );
        let req = json!({"match":[{"from":"x","edge":"r","to":"y","relation":"popular"}],"return":["r"],"limit":1});
        assert_eq!(db.query(&req)?, json!([{"r":least}]));
        drop(stmt);
        db.insert(id_core::portable_graph::property(
            &least,
            "weight",
            &json!(42),
        )?)?;
        let view = super::super::syntax::parse(
            "MATCH (x)-[r:popular]->(y) RETURN r,r.weight AS w,x.label AS source LIMIT 1",
        )?;
        assert_eq!(db.query(&view)?, json!([{"r":least,"w":42,"source":"A"}]));
        // A bound hub exceeds the visit limit unless we seek by relation.
        let rare = db.insert(link(&a, "rare", &b, "", false)?)?;
        for bind in [json!({"x":a}), json!({"y":b}), json!({"r":rare})] {
            let query = json!({"match":[{"from":"x","edge":"r","to":"y","relation":"rare"}],
                "bind":bind,"return":["r"]});
            assert_eq!(db.query(&query)?, json!([{"r":rare}]));
        }
        Ok(())
    }

    #[test]
    fn test_union_join_with_third_store_evidence() -> Result<()> {
        use id_core::portable_graph::{link, property};
        use serde_json::json;
        // Oracle: a query over the full closed union includes a second hop
        // from a store that lacks the bound start and a predicate from a
        // store that contains no links. Repeated stores introduce no rows.
        let dir = tempfile::tempdir()?;
        let mut left = GraphStore::open(&dir.path().join("left"), 0)?;
        let mut right = GraphStore::open(&dir.path().join("right"), 0)?;
        let mut annotations = GraphStore::open(&dir.path().join("annotations"), 0)?;
        let a = left.insert(file(&cid(b"a"), 1, "A", &[], "bytes")?)?;
        let shared = file(&cid(b"b"), 1, "B", &[], "bytes")?;
        let b = left.insert(shared.clone())?;
        right.insert(shared.clone())?;
        annotations.insert(shared)?;
        let c = right.insert(file(&cid(b"c"), 1, "C", &[], "bytes")?)?;
        let first = left.insert(link(&a, "cites", &b, "", false)?)?;
        let second = right.insert(link(&b, "cites", &c, "", false)?)?;
        annotations.insert(property(&b, "id", &json!(7))?)?;
        left.insert(link(&a, "unrelated", &first, "", false)?)?;
        let mut req = json!({
            "match":[{"from":"x","edge":"e","to":"y","relation":"cites"},
                     {"from":"y","edge":"f","to":"z","relation":"cites"}],
            "bind":{"x":a},
            "where":[{"var":"y","key":"prop:id","value":7}],
            "return":["e","f"]
        });
        let stores = [&left, &right, &annotations, &left];
        let full = [left.snapshot()?, right.snapshot()?, annotations.snapshot()?]
            .into_iter()
            .flatten()
            .collect::<Objects>();
        let expected = json!([{"e":first,"f":second}]);
        assert_eq!(super::super::query::query(&full, &req)?, expected);
        assert_eq!(GraphStore::query_union(&stores, &req)?, expected);
        assert_eq!(GraphStore::query_union(&[&left, &right], &req)?, json!([]));
        assert!(GraphStore::query_union(&[], &req).is_err());
        assert!(GraphStore::query_union(&[&left; 9], &req).is_err());
        req["match"][1] = json!({"from":"y","edge":"f","to":"z"});
        assert_eq!(GraphStore::query_union(&stores, &req)?, expected);
        Ok(())
    }

    #[test]
    fn test_indexed_links_to_links_and_shared_edges() -> Result<()> {
        use id_core::portable_graph::{link, property};
        use serde_json::json;
        // Oracle: exact-relation extraction agrees with the pure query on
        // a full snapshot for an edge endpoint and attached annotation.
        let dir = tempfile::tempdir()?;
        let mut db = GraphStore::open(dir.path(), 0)?;
        let a = db.insert(file(&cid(b"a"), 1, "A", &[], "bytes")?)?;
        let b = db.insert(file(&cid(b"b"), 1, "B", &[], "bytes")?)?;
        let shared = db.insert(link(&a, "same", &b, "", true)?)?;
        let evidence = db.insert(link(&b, "supports", &shared, "", false)?)?;
        let score = db.insert(property(&shared, "score", &json!(95))?)?;
        let unrelated = db.insert(property(&shared, "unrelated", &json!("no"))?)?;
        let req = json!({
            "match":[{"from":"x","edge":"e","to":"y","relation":"same","direction":"undirected"},
                     {"from":"y","edge":"proof","to":"e","relation":"supports"}],
            "where":[{"var":"e","key":"score","value":95}],
            "return":["proof"]
        });
        for direction in ["out", "in", "undirected", "either"] {
            let single = json!({"match":[{"from":"x","edge":"e","to":"y","relation":"same","direction":direction}],
                              "return":["x","e","y"],"limit":1});
            assert_eq!(
                db.query(&single)?,
                super::super::query::query(&db.snapshot()?, &single)?
            );
        }
        let scope = db.query_scope(&req)?;
        assert!(scope.contains_key(&score) && !scope.contains_key(&unrelated));
        assert_eq!(
            db.query(&req)?,
            super::super::query::query(&db.snapshot()?, &req)?
        );
        assert_eq!(db.query(&req)?, json!([{"proof":evidence}]));
        Ok(())
    }

    #[test]
    fn test_many_aliases_and_inconsistent_batch_rollback() -> Result<()> {
        // Oracle: each label survives by ID, every descriptor shares one
        // hash and a contradictory size aborts the whole transaction.
        let root = tempfile::tempdir()?;
        let mut store = GraphStore::open(root.path(), 0)?;
        let hash = cid(b"z");
        let mut batch = Objects::new();
        for i in 0..1024 {
            let obj = file(&hash, 1, &format!("alias-{i}"), &[], "bytes")?;
            batch.insert(validate(&obj)?, obj);
        }
        let bad = file(&hash, 2, "bad", &[], "bytes")?;
        let id = validate(&bad)?;
        batch.insert(id.clone(), bad.clone());
        assert!(store.merge(&batch, BTreeMap::new()).is_err());
        assert!(store.snapshot()?.is_empty());
        batch.remove(&id);
        store.merge(&batch, BTreeMap::new())?;
        store.merge(&batch, BTreeMap::new())?;
        assert!(store.insert(bad).is_err());
        assert_eq!(store.snapshot()?, batch);
        assert_eq!(inventory(&batch)?.len(), 1);
        Ok(())
    }
}
