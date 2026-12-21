//! Isolated public replay graph. A pin authenticates a container only.
//! Payloads, even signed receipts, are never interpreted by this store.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Mutex,
};

use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signature, VerifyingKey};
use id_core::{
    graph::{
        term::{ObjectRef, Triple},
        version::SucceedsEdge,
    },
    id_shape::{ContentId, HashProfile},
    json_unique::from_slice_without_duplicate_keys,
};
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize};

/// Maximum size of the complete UTF-8 object.
pub const MAX_BYTES: usize = 4 * 1024 * 1024;
/// Maximum number of inventory entries per round trip.
pub const PAGE: usize = 32;
const MAX_OBJECTS: usize = 4096;
const MAX_STORAGE: usize = 256 * 1024 * 1024;
const QUARANTINE: usize = 64 * 1024 * 1024;
const OBJECTS: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("public_replays_v1");
const EDGES: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("public_replay_predecessor_v1");
// The existing profile hashes exact UTF-8 text using SHA-256.
const PROFILE: HashProfile = HashProfile::AtlasChunkSha256Utf8;

/// Disposition under this reader's current key set. Never a score verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trust {
    /// Strict Ed25519 verification and a local pin.
    Pinned,
    /// No issuer or signature.
    Unsigned,
    /// Signature verifies but the key is not pinned.
    Unpinned,
    /// Malformed signing material or a failed verification.
    Invalid,
}

/// Metadata computed locally from the bytes. Only Pinned is visible by default.
#[derive(Debug, Clone, Serialize)]
pub struct Evidence {
    /// SHA-256 of the complete canonical envelope.
    pub id: String,
    /// Local signature decision.
    pub trust: Trust,
    /// Original byte count.
    pub size: usize,
}

// Field order is part of the signed message. Never sort or normalize peer input.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    schema: String,
    namespace: String,
    kind: String,
    previous: Option<String>,
    issuer: Option<String>,
    payload: String,
    signature: Option<String>,
}

fn decode<const N: usize>(value: &str) -> Result<[u8; N]> {
    ensure!(
        value.len() == 2 * N && !value.bytes().any(|b| b.is_ascii_uppercase()),
        "expected lowercase hex"
    );
    let mut out = [0; N];
    hex::decode_to_slice(value, &mut out)?;
    Ok(out)
}

fn reference(id: &str) -> Result<ObjectRef> {
    Ok(ObjectRef::Content(ContentId::new(PROFILE, decode(id)?)))
}

/// Reject spellings that could alias a cursor, URL or graph key.
pub fn check_id(id: &str) -> Result<()> {
    decode::<32>(id).map(|_| ())
}

impl Envelope {
    fn verify(&self, pins: &BTreeSet<String>) -> Result<Trust> {
        if self.issuer.is_none() && self.signature.is_none() {
            return Ok(Trust::Unsigned);
        }
        let issuer = self.issuer.as_deref().context("missing issuer")?;
        let key = VerifyingKey::from_bytes(&decode(issuer)?)?;
        let signature = Signature::from_bytes(&decode(
            self.signature.as_deref().context("missing signature")?,
        )?);
        #[derive(Serialize)]
        struct Message<'a> {
            schema: &'a str,
            namespace: &'a str,
            kind: &'a str,
            previous: &'a Option<String>,
            issuer: &'a str,
            payload: &'a str,
        }
        let body = Message {
            schema: &self.schema,
            namespace: &self.namespace,
            kind: &self.kind,
            previous: &self.previous,
            issuer,
            payload: &self.payload,
        };
        key.verify_strict(&serde_json::to_vec(&body)?, &signature)?;
        Ok(if pins.contains(issuer) {
            Trust::Pinned
        } else {
            Trust::Unpinned
        })
    }
}

fn inspect(bytes: &[u8], pins: &BTreeSet<String>) -> Result<(Evidence, Option<SucceedsEdge>)> {
    ensure!(bytes.len() <= MAX_BYTES, "replay object too large");
    let object: Envelope = from_slice_without_duplicate_keys(bytes)?;
    ensure!(
        object.schema == "id.replay.public/v1" && object.namespace == "public/replays",
        "wrong replay namespace or schema"
    );
    ensure!(
        matches!(
            object.kind.as_str(),
            "run" | "receipt" | "artifact" | "encrypted"
        ),
        "unsupported replay kind"
    );
    // Match the Launchpad string limits, including supplementary Unicode.
    ensure!(
        object
            .issuer
            .as_deref()
            .is_none_or(|s| s.encode_utf16().count() <= 256)
            && object
                .signature
                .as_deref()
                .is_none_or(|s| s.encode_utf16().count() <= 512),
        "malformed signing material exceeds budget"
    );
    ensure!(
        serde_json::to_vec(&object)? == bytes,
        "expected canonical replay JSON"
    );
    STANDARD
        .decode(&object.payload)
        .context("invalid replay payload")?;
    let id = hex::encode(PROFILE.digest(bytes)?);
    let edge = if let Some(previous) = &object.previous {
        ensure!(previous != &id, "self reference");
        Some(SucceedsEdge::new(reference(previous)?, reference(&id)?))
    } else {
        None
    };
    let trust = object.verify(pins).unwrap_or(Trust::Invalid);
    Ok((
        Evidence {
            id,
            trust,
            size: bytes.len(),
        },
        edge,
    ))
}

#[derive(Default)]
struct Inventory {
    entries: BTreeMap<String, Trust>,
    bytes: usize,
    quarantined: usize,
    untrusted_count: usize,
}

impl Inventory {
    fn add(&mut self, e: Evidence) {
        self.bytes += e.size;
        if e.trust != Trust::Pinned {
            self.quarantined += e.size;
            self.untrusted_count += 1;
        }
        self.entries.insert(e.id, e.trust);
    }
}

/// Trust is a local projection rebuilt from the canonical bytes on every open.
/// This database is independent of account, private and general graph stores.
pub struct ReplayGraph {
    db: Database,
    pins: BTreeSet<String>,
    inventory: Mutex<Inventory>,
}

impl std::fmt::Debug for ReplayGraph {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReplayGraph").finish_non_exhaustive()
    }
}

impl ReplayGraph {
    /// Open an exclusive database and recompute the bounded inventory.
    pub fn open(dir: &Path, pins: &[String]) -> Result<Self> {
        for pin in pins {
            VerifyingKey::from_bytes(&decode(pin)?)?;
        }
        let pins = pins.iter().cloned().collect();
        std::fs::create_dir_all(dir)?;
        let db = Database::create(dir.join("public-replays.redb"))?;
        let tx = db.begin_write()?;
        tx.open_table(OBJECTS)?;
        tx.open_table(EDGES)?;
        tx.commit()?;
        let mut inventory = Inventory::default();
        for row in db.begin_read()?.open_table(OBJECTS)?.iter()? {
            let (id, value) = row?;
            let (e, _) = inspect(value.value(), &pins)?;
            ensure!(id.value() == e.id, "corrupt replay key");
            inventory.add(e);
            ensure!(
                inventory.entries.len() <= MAX_OBJECTS && inventory.bytes <= MAX_STORAGE,
                "public store exceeds budget"
            );
        }
        Ok(Self {
            db,
            pins,
            inventory: Mutex::new(inventory),
        })
    }

    fn index(&self) -> Result<std::sync::MutexGuard<'_, Inventory>> {
        self.inventory
            .lock()
            .map_err(|_| anyhow::anyhow!("replay inventory unavailable"))
    }

    /// Persist immutable bytes and the predecessor claim atomically. A pull
    /// supplies an expected ID. A deposit cannot supply its own storage key.
    pub fn put(&self, bytes: &[u8], expected: Option<&str>) -> Result<Evidence> {
        let (e, edge) = inspect(bytes, &self.pins)?;
        ensure!(expected.is_none_or(|id| id == e.id), "replay ID mismatch");
        let mut inventory = self.index()?;
        if inventory.entries.contains_key(&e.id) {
            return Ok(e);
        }
        ensure!(
            inventory.entries.len() < MAX_OBJECTS && inventory.bytes + bytes.len() <= MAX_STORAGE,
            "public replay store full"
        );
        ensure!(
            e.trust == Trust::Pinned
                || (inventory.quarantined + bytes.len() <= QUARANTINE
                    && inventory.untrusted_count < MAX_OBJECTS / 4),
            "quarantine full"
        );
        let tx = self.db.begin_write()?;
        tx.open_table(OBJECTS)?.insert(e.id.as_str(), bytes)?;
        if let Some(link) = edge {
            tx.open_table(EDGES)?
                .insert(e.id.as_str(), link.to_triple().to_bytes()?.as_slice())?;
        }
        tx.commit()?;
        inventory.add(e.clone());
        Ok(e)
    }

    /// Read by actual hash and recheck local trust before exposing any bytes.
    pub fn get(&self, id: &str, include_untrusted: bool) -> Result<(Evidence, Vec<u8>)> {
        check_id(id)?;
        let tx = self.db.begin_read()?;
        let bytes = tx
            .open_table(OBJECTS)?
            .get(id)?
            .context("replay unavailable")?
            .value()
            .to_vec();
        let (e, _) = inspect(&bytes, &self.pins)?;
        ensure!(
            e.id == id && (include_untrusted || e.trust == Trust::Pinned),
            "replay unavailable"
        );
        Ok((e, bytes))
    }

    /// Get the signer's predecessor claim. A link never confers trust on its target.
    pub fn predecessor(&self, id: &str) -> Result<Option<SucceedsEdge>> {
        let (_, bytes) = self.get(id, false)?;
        let (_, claim) = inspect(&bytes, &self.pins)?;
        let tx = self.db.begin_read()?;
        let edge = if let Some(row) = tx.open_table(EDGES)?.get(id)? {
            Some(SucceedsEdge::from_triple(&Triple::from_bytes(
                row.value(),
            )?)?)
        } else {
            None
        };
        ensure!(edge == claim, "corrupt predecessor");
        Ok(edge)
    }

    /// Bounded lexicographic inventory with an exclusive content-ID cursor.
    pub fn page(&self, after: Option<&str>, include_untrusted: bool) -> Result<Vec<String>> {
        use std::ops::Bound::{Excluded, Unbounded};
        if let Some(cursor) = after {
            check_id(cursor)?;
        }
        Ok(self
            .index()?
            .entries
            .range::<str, _>((Excluded(after.unwrap_or("")), Unbounded))
            .filter(|(_, trust)| include_untrusted || **trust == Trust::Pinned)
            .take(PAGE)
            .map(|(id, _)| id.clone())
            .collect())
    }

    /// Whether another download of these bytes can be skipped.
    pub fn contains(&self, id: &str) -> Result<bool> {
        Ok(self.index()?.entries.contains_key(id))
    }
}
