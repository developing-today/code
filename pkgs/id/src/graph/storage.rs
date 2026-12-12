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
            .query_row("SELECT descriptor FROM objects WHERE id=?1", [id], |r| {
                r.get(0)
            })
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

    /// Query a bounded snapshot without changing it.
    pub fn query(&self, request: &Value) -> Result<Value> {
        let Some(scope) = super::query::neighborhood(request)? else {
            return super::query::query(&self.snapshot()?, request);
        };
        // The grammar guarantees a connected pattern. After n expansions
        // every possible binding lies in this neighborhood. Include the
        // edge ID in the frontier so links to links are traversable.
        let mut incident = self.db.prepare(
            "SELECT id, json_extract(CAST(descriptor AS TEXT), '$.from'),
                        json_extract(CAST(descriptor AS TEXT), '$.to')
             FROM objects WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link'
             AND id=?1
             UNION ALL
             SELECT id, json_extract(CAST(descriptor AS TEXT), '$.from'),
                        json_extract(CAST(descriptor AS TEXT), '$.to')
             FROM objects WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link'
             AND json_extract(CAST(descriptor AS TEXT), '$.from')=?1
             UNION ALL
             SELECT id, json_extract(CAST(descriptor AS TEXT), '$.from'),
                        json_extract(CAST(descriptor AS TEXT), '$.to')
             FROM objects WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link'
             AND json_extract(CAST(descriptor AS TEXT), '$.to')=?1",
        )?;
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
                let mut rows = incident.query([id])?;
                while let Some(row) = rows.next()? {
                    visits += 1;
                    ensure!(visits <= 100_000, "graph neighborhood work limit");
                    let edge: String = row.get(0)?;
                    if edges.insert(edge.clone()) {
                        next.extend([edge, row.get(1)?, row.get(2)?]);
                    }
                }
            }
            frontier = next;
        }
        let roots: Vec<_> = edges.into_iter().collect();
        let objects = self.dependencies(&roots, false, false, &scope.keys)?;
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
        for bytes in plan.documents() {
            let (hash, tmp) = self.stage(&mut io::Cursor::new(bytes), bytes.len() as u64, None)?;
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
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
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
mod tests {
    use super::*;
    use id_core::portable_graph::cid;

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
