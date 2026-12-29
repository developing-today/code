//! Private, durable graph documents (#32506).
//!
//! The host checks note access and the signed note revisions before entering
//! this store. This database is intentionally separate from whole-node range
//! sync. It stores exact PM bytes, signed author operations and the host's
//! order index together. The private session record alone holds its roster.
use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use p2panda_core::Hash;
use redb::{
    Database, ReadTransaction, ReadableDatabase as _, ReadableTable, Table, TableDefinition,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

pub mod audit;
mod author;
mod chunks;
mod close;
mod wire;
pub mod witness;
pub use author::{Batch, DocumentConflict, Session, SignedBatch};
pub use close::access::{AccessChange, AccessEvent, AccessOp};
pub use close::merge::MergeChange;
pub use close::{ClosedSession, SessionClose, SessionRecord};

const RECORDS: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("collab_records_v1");
type Rows<'a> = Table<'a, &'static str, &'static [u8]>;
const DESCRIPTOR: &str = "id.collab.descriptor/v1";
const SNAPSHOT: &str = "id.collab.snapshot/v1";
const GRAPH: &str = "content/raw-blake3-256.";
const MAX_INDEX: u64 = (1 << 53) - 1;

fn key(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn graph(s: &str) -> bool {
    s.strip_prefix(GRAPH).is_some_and(key)
}

fn digest(bytes: &[u8]) -> String {
    format!("{GRAPH}{}", Hash::digest(bytes).to_hex())
}

fn level(s: &str) -> Result<usize> {
    ["public", "internal", "private", "sensitive"]
        .iter()
        .position(|name| *name == s)
        .context("unknown document classification")
}

fn get<T: DeserializeOwned + Serialize>(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    k: &str,
) -> Result<Option<T>> {
    let Some(data) = rows.get(k)? else {
        return Ok(None);
    };
    let value = serde_json::from_slice(data.value())?;
    ensure!(
        serde_json::to_vec(&value)? == data.value(),
        "noncanonical document row"
    );
    Ok(Some(value))
}

fn put(rows: &mut Rows<'_>, k: &str, value: &impl Serialize) -> Result<()> {
    rows.insert(k, serde_json::to_vec(value)?.as_slice())?;
    Ok(())
}

/// Stable namespace or group. The display name is a separate binding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owner {
    /// Namespace or group.
    pub kind: String,
    /// Graph ID of the owning identity.
    pub id: String,
}

/// Editor pinned at creation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Editor {
    /// Exact editor schema.
    pub schema: String,
    /// Verified editor build graph ID.
    pub build: String,
}

/// Compact descriptor payload in the #32708 interchange order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Descriptor {
    /// Wire schema.
    pub schema: String,
    /// Signed note.create operation ID.
    pub origin: String,
    /// Stable owner.
    pub owner: Owner,
    /// One of the four editable modes.
    pub mode: String,
    /// Pinned schema and build.
    pub editor: Editor,
    /// Classification of the entire document.
    pub classification: String,
}

impl Descriptor {
    /// Construct a descriptor from an authorized note and editor.
    pub fn new(
        origin: &str,
        owner_kind: &str,
        owner_id: &str,
        mode: &str,
        build: &str,
        classification: &str,
    ) -> Result<Self> {
        let editor = if mode == "raw" {
            "rawSchema"
        } else {
            "richSchema"
        };
        let descriptor = Self {
            schema: DESCRIPTOR.into(),
            origin: origin.into(),
            owner: Owner {
                kind: owner_kind.into(),
                id: owner_id.into(),
            },
            mode: mode.into(),
            editor: Editor {
                schema: editor.into(),
                build: build.into(),
            },
            classification: classification.into(),
        };
        descriptor.id()?;
        Ok(descriptor)
    }

    /// Graph file ID. The descriptor payload digest alone is not this ID.
    pub fn id(&self) -> Result<String> {
        let stamp = level(&self.classification)?;
        ensure!(
            self.schema == DESCRIPTOR
                && key(&self.origin)
                && graph(&self.owner.id)
                && (self.owner.kind == "group" || (self.owner.kind == "namespace" && stamp <= 2))
                && matches!(self.mode.as_str(), "rich" | "markdown" | "plain" | "raw")
                && self.editor.schema
                    == (if self.mode == "raw" {
                        "rawSchema"
                    } else {
                        "richSchema"
                    })
                && graph(&self.editor.build),
            "invalid document descriptor"
        );
        let bytes = serde_json::to_vec(self)?;
        let file = serde_json::json!({
            "format":"record", "hash":digest(&bytes), "kind":"file",
            "label":DESCRIPTOR, "size":bytes.len(), "sources":[]
        });
        Ok(digest(&serde_json::to_vec(&file)?))
    }
}

/// Inclusive session position persisted by a checkpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Through {
    /// Host session.
    pub session: String,
    /// Zero-based batch sequence.
    pub sequence: u64,
    /// Signed operation ID.
    pub operation: String,
    /// PM version after all steps in this batch.
    pub version: u64,
}

/// Immutable signed note revision's snapshot projection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    /// Wire schema.
    pub schema: String,
    /// Descriptor ID.
    pub doc: String,
    /// Inherited stamp.
    pub classification: String,
    /// Signed revision ID.
    pub head: String,
    /// Parent revision IDs in the signed order.
    pub parents: Vec<String>,
    /// Last included batch, if any.
    pub through: Option<Through>,
    /// Whole-content PM hash.
    pub snapshot: String,
    /// Exact encoded length.
    pub bytes: u64,
    /// Content-defined chunk manifest for large values.
    pub manifest: Option<String>,
}

/// The same sorted, indented UTF-8 JSON used by the editor's PM save path.
pub fn snapshot_bytes(pm: &Value) -> Result<Vec<u8>> {
    ensure!(
        pm.get("type").and_then(Value::as_str) == Some("doc"),
        "not a PM document"
    );
    let mut fields = vec![pm];
    while let Some(field) = fields.pop() {
        match field {
            Value::Object(map) => {
                ensure!(
                    map.keys()
                        .all(|name| name.starts_with(|c: char| c.is_ascii_alphabetic())
                            && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')),
                    "invalid PM field"
                );
                fields.extend(map.values());
            }
            Value::Array(array) => fields.extend(array),
            Value::Number(n) => ensure!(
                n.as_i64().is_some_and(|v| v.unsigned_abs() <= MAX_INDEX),
                "unsafe PM coordinate"
            ),
            _ => {}
        }
    }
    let mut canonical = pm.clone();
    canonical.sort_all_objects();
    Ok(serde_json::to_vec_pretty(&canonical)?)
}

/// Whole-content PM graph ID, independent of storage chunk boundaries.
pub fn snapshot_id(pm: &Value) -> Result<String> {
    Ok(digest(&snapshot_bytes(pm)?))
}

fn descriptor(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    doc: &str,
    ceiling: &str,
) -> Result<Descriptor> {
    ensure!(graph(doc), "invalid document ID");
    let d: Descriptor = get(rows, doc)?.context("unknown document")?;
    ensure!(d.id()? == doc, "descriptor commitment mismatch");
    ensure!(
        level(&d.classification)? <= level(ceiling)?,
        "document above ceiling"
    );
    Ok(d)
}

fn revision(
    rows: &impl ReadableTable<&'static str, &'static [u8]>,
    doc: &str,
    head: &str,
    d: &Descriptor,
) -> Result<Snapshot> {
    ensure!(key(head), "invalid revision");
    let s: Snapshot = get(rows, &format!("{doc}/revision/{head}"))?.context("unknown revision")?;
    ensure!(
        s.schema == SNAPSHOT
            && s.doc == doc
            && s.head == head
            && s.classification == d.classification
            && s.parents.is_empty() == (head == d.origin)
            && s.parents.len() <= 32
            && s.parents.iter().all(|id| key(id) && id != head)
            && s.parents.iter().collect::<BTreeSet<_>>().len() == s.parents.len()
            && graph(&s.snapshot)
            && (1..=MAX_INDEX).contains(&s.bytes)
            && s.manifest.as_deref().is_none_or(graph),
        "invalid checkpoint"
    );
    Ok(s)
}

/// Private store. The caller authenticates namespace, write and read grants.
/// All projections additionally enforce the supplied classification ceiling.
#[derive(Debug)]
pub struct DocumentLog {
    db: Database,
}

impl DocumentLog {
    /// Open a dedicated database file, creating it only when necessary.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let db = Database::create(path)?;
        let tx = db.begin_write()?;
        tx.open_table(RECORDS)?;
        tx.commit()?;
        Ok(Self { db })
    }

    /// Reopen a host-owned store for CLI queries without provisioning or
    /// migrating a database. Refuse links anywhere in the supplied path.
    pub fn open_existing(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        for component in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
            let kind = std::fs::symlink_metadata(component)?.file_type();
            ensure!(
                if component == path {
                    kind.is_file()
                } else {
                    kind.is_dir()
                },
                "expected a regular document database under real directories"
            );
        }
        let db = Database::open(path)?;
        db.begin_read()?.open_table(RECORDS)?;
        Ok(Self { db })
    }

    /// Return the checked descriptor for a resolved document ID.
    pub fn descriptor(&self, doc: &str, ceiling: &str) -> Result<Descriptor> {
        let tx = self.db.begin_read()?;
        descriptor(&tx.open_table(RECORDS)?, doc, ceiling)
    }

    /// Create the descriptor and its first checkpoint atomically.
    pub fn create(&self, d: &Descriptor, pm: &Value) -> Result<Snapshot> {
        ensure!(
            d.owner.kind != "group" || level(&d.classification)? < 2,
            "group document requires encrypted storage"
        );
        self.save(&d.id()?, &d.origin, &[], None, pm, Some(d), |_, _, _, _| {
            Ok(())
        })
    }

    /// Persist a signed revision. A save from a stale parent creates a
    /// distinct head. Only an explicit multi-parent revision joins heads.
    pub fn checkpoint(
        &self,
        doc: &str,
        head: &str,
        parents: &[String],
        through: Option<Through>,
        pm: &Value,
    ) -> Result<Snapshot> {
        ensure!(!parents.is_empty(), "missing checkpoint parent");
        self.save(doc, head, parents, through, pm, None, |_, _, _, _| Ok(()))
    }

    fn save(
        &self,
        doc: &str,
        head: &str,
        parents: &[String],
        through: Option<Through>,
        pm: &Value,
        create: Option<&Descriptor>,
        attest: impl FnOnce(&mut Rows<'_>, &Descriptor, &Snapshot, &[u8]) -> Result<()>,
    ) -> Result<Snapshot> {
        self.save_with_proof(doc, head, parents, through, pm, create, None, attest)
    }

    fn save_with_proof(
        &self,
        doc: &str,
        head: &str,
        parents: &[String],
        through: Option<Through>,
        pm: &Value,
        create: Option<&Descriptor>,
        proof: Option<&[SignedBatch]>,
        attest: impl FnOnce(&mut Rows<'_>, &Descriptor, &Snapshot, &[u8]) -> Result<()>,
    ) -> Result<Snapshot> {
        ensure!(
            key(head)
                && parents.len() <= 32
                && !parents.iter().any(|p| p == head)
                && parents.iter().collect::<BTreeSet<_>>().len() == parents.len(),
            "invalid revision"
        );
        let bytes = snapshot_bytes(pm)?;
        let tx = self.db.begin_write()?;
        let mut rows = tx.open_table(RECORDS)?;
        let revisions = format!("{doc}/heads");
        let position = format!("{doc}/revision/{head}");
        let mut heads: BTreeSet<String> = get(&rows, &revisions)?.unwrap_or_default();
        if let Some(d) = create {
            if let Some(existing) = get::<Descriptor>(&rows, doc)? {
                ensure!(existing == *d && !heads.is_empty(), "descriptor conflict");
            } else {
                ensure!(heads.is_empty(), "missing document descriptor");
                put(&mut rows, doc, d)?;
            }
        }
        let d = descriptor(&rows, doc, "sensitive")?;
        let ancestors = parents
            .iter()
            .map(|p| revision(&rows, doc, p, &d))
            .collect::<Result<Vec<_>>>()?;
        let snapshot = Snapshot {
            schema: SNAPSHOT.into(),
            doc: doc.into(),
            classification: d.classification.clone(),
            head: head.into(),
            parents: parents.to_vec(),
            through,
            snapshot: digest(&bytes),
            bytes: u64::try_from(bytes.len())?,
            manifest: chunks::store(&tx, &bytes)?,
        };
        if let Some(operations) = proof {
            witness::exchange::stage(&mut rows, &snapshot, operations)?;
        }
        if let Some(last) = &snapshot.through {
            let session = match witness::exchange::received(&rows, &snapshot)? {
                Some(verified) => verified.opening,
                None => author::verify_through(&rows, doc, last, &d.classification)?,
            };
            ensure!(
                ancestors.iter().any(|s| s.head == session.initial_head
                    || s.through
                        .as_ref()
                        .is_some_and(|p| p.session == last.session && p.sequence < last.sequence)),
                "checkpoint is not descended from this session"
            );
        }
        if let Some(existing) = get::<Snapshot>(&rows, &position)? {
            ensure!(
                existing == snapshot,
                "revision already names different content"
            );
        } else {
            heads.retain(|id| !parents.contains(id));
            heads.insert(head.into());
            put(&mut rows, &position, &snapshot)?;
            put(&mut rows, &revisions, &heads)?;
        }
        // Also recheck the live grant and fold on a retry. A refusal rolls back
        // the chunks, revision, head movement and witness together.
        attest(&mut rows, &d, &snapshot, &bytes)?;
        drop(rows);
        tx.commit()?;
        Ok(snapshot)
    }

    /// Read an exact revision without consulting any mutable name.
    pub fn snapshot(&self, doc: &str, head: &str, ceiling: &str) -> Result<(Snapshot, Vec<u8>)> {
        self.read_snapshot(&self.db.begin_read()?, doc, Some(head), ceiling)
    }

    /// Resolve only an unambiguous head, inside a single read transaction.
    pub fn latest(&self, doc: &str, ceiling: &str) -> Result<(Snapshot, Vec<u8>)> {
        self.read_snapshot(&self.db.begin_read()?, doc, None, ceiling)
    }

    fn read_snapshot(
        &self,
        tx: &ReadTransaction,
        doc: &str,
        pin: Option<&str>,
        ceiling: &str,
    ) -> Result<(Snapshot, Vec<u8>)> {
        let rows = tx.open_table(RECORDS)?;
        let d = descriptor(&rows, doc, ceiling)?;
        let head = match pin {
            Some(id) => id.to_owned(),
            None => {
                let heads: Vec<String> =
                    get(&rows, &format!("{doc}/heads"))?.context("missing heads")?;
                ensure!(heads.len() == 1, "ambiguous document heads");
                heads[0].clone()
            }
        };
        let s = revision(&rows, doc, &head, &d)?;
        if let Some(last) = &s.through
            && witness::exchange::received(&rows, &s)?.is_none()
        {
            author::verify_through(&rows, doc, last, &d.classification)?;
        }
        let bytes = chunks::load(tx, &s.snapshot, s.bytes, s.manifest.as_deref())?;
        ensure!(
            s.bytes == u64::try_from(bytes.len())? && digest(&bytes) == s.snapshot,
            "snapshot commitment mismatch"
        );
        Ok((s, bytes))
    }
}
