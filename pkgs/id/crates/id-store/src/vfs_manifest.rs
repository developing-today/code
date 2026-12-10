//! The `atlas.vfs-manifest/v1` sidecar manifest (#18488, second
//! slice).
//!
//! Design of record: `doc/2026-11-25T01-16-52Z_design_atlas_vfs_h2_tables_manifest_14178/note.md`
//! (H2, #14178), §4. A manifest seals one bucket generation of one
//! scope: the signed records folded after the previous manifest's
//! epoch, up to and including its own, in fold order, with the scope
//! cursor and the `vfs_locations` projection summary at that epoch.
//!
//! - [`EpochKey`] is the fold position `(generation, rank,
//!   sequence)` as text that sorts in fold order (§4.1).
//! - [`Layout`] gives the object keys beside the bucket, with
//!   namespace and tenant scope percent-encoded as path segments
//!   (§4.2).
//! - [`ManifestBody`] is the manifest without its signature;
//!   [`ManifestBody::sign`] gives the stored bytes, and
//!   [`Manifest::read`] reads stored bytes back, refusing anything
//!   that is not canonical, not this format, or not signed by the key
//!   it names (§4.3).
//! - [`verify_chain`] checks a genesis-first run of manifests the way
//!   rebuild step 2 does (§5): each `previous` names the manifest
//!   before it by epoch and id, and each manifest's records start
//!   after its predecessor's epoch and end at its own.
//!
//! The manifest is authority only for which records fold, in which
//! order; fetching and folding them is the rebuild slice.

use ed25519_dalek::{Signature, Signer as _, SigningKey, Verifier as _, VerifyingKey};
use serde_json::{Map, Value as Json};

use id_core::vfs_location;

use crate::location_index::{LocationTombstoneV1, ScopeCursor, TombstoneId};
use crate::sidecar_snapshot::{SidecarEnvelopeV1, SnapshotId};
use crate::vfs_rows::ProjectionSummary;

/// The manifest format id, which is also its signing domain.
pub const MANIFEST_FORMAT: &str = "atlas.vfs-manifest/v1";

/// The only signature suite a manifest uses.
pub const MANIFEST_SUITE: &str = "ed25519";

/// Directory of the sealed manifests beside the bucket.
pub const SNAPSHOTS_DIR: &str = "vfs-snapshots";

/// Directory of the record objects beside the bucket.
pub const RECORDS_DIR: &str = "vfs-records";

/// A fold position: `(generation, rank, sequence)`. A snapshot at
/// generation `g` is `(g, 0, 0)`; a tombstone issued against
/// generation `g` with sequence `s` is `(g, 1, s)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EpochKey {
    /// Chain generation (a tombstone's basis generation).
    pub generation: u64,
    /// 0 for a snapshot, 1 for a tombstone.
    pub rank: u8,
    /// The tombstone's per-scope sequence; 0 for a snapshot.
    pub sequence: u64,
}

impl EpochKey {
    /// The position of a snapshot at `generation`.
    #[must_use]
    pub const fn snapshot(generation: u64) -> Self {
        Self {
            generation,
            rank: 0,
            sequence: 0,
        }
    }

    /// The position of a tombstone issued against `basis` with
    /// `sequence`.
    #[must_use]
    pub const fn tombstone(basis: u64, sequence: u64) -> Self {
        Self {
            generation: basis,
            rank: 1,
            sequence,
        }
    }

    /// The text key: generation and sequence as 20-digit
    /// zero-padded decimals, so keys sort in fold order.
    #[must_use]
    pub fn to_text(self) -> String {
        format!(
            "{:020}.{}.{:020}",
            self.generation, self.rank, self.sequence
        )
    }

    /// Parses a text key, exactly as [`EpochKey::to_text`] writes it.
    ///
    /// # Errors
    ///
    /// [`ManifestError::Field`] for anything else.
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let bad = ManifestError::Field {
            field: "epoch",
            problem: "is not <20 digits>.<0|1>.<20 digits>",
        };
        let mut parts = text.split('.');
        let (Some(generation), Some(rank), Some(sequence), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(bad);
        };
        let digits = |part: &str| part.len() == 20 && part.bytes().all(|b| b.is_ascii_digit());
        if !digits(generation) || !digits(sequence) {
            return Err(bad);
        }
        let rank = match rank {
            "0" => 0,
            "1" => 1,
            _ => return Err(bad),
        };
        let (Ok(generation), Ok(sequence)) = (generation.parse(), sequence.parse()) else {
            return Err(bad);
        };
        let key = Self {
            generation,
            rank,
            sequence,
        };
        if rank == 0 && sequence != 0 {
            return Err(bad);
        }
        Ok(key)
    }

    fn to_json(self) -> Json {
        Json::Array(vec![
            Json::from(self.generation),
            Json::from(self.rank),
            Json::from(self.sequence),
        ])
    }

    fn from_json(value: &Json) -> Result<Self, ManifestError> {
        let bad = ManifestError::Field {
            field: "records.order",
            problem: "must be [generation, rank, sequence]",
        };
        let Some([generation, rank, sequence]) = value.as_array().map(Vec::as_slice) else {
            return Err(bad);
        };
        let (Some(generation), Some(rank), Some(sequence)) =
            (generation.as_u64(), rank.as_u64(), sequence.as_u64())
        else {
            return Err(bad);
        };
        match rank {
            0 if sequence == 0 => Ok(Self::snapshot(generation)),
            1 => Ok(Self::tombstone(generation, sequence)),
            _ => Err(bad),
        }
    }
}

const UPPER_HEX: &[u8; 16] = b"0123456789ABCDEF";

/// Percent-encodes a label as one path segment: RFC 3986 unreserved
/// characters kept, every other byte `%XX` (§4.2).
#[must_use]
pub fn path_segment(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    for byte in label.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(UPPER_HEX[usize::from(byte >> 4)]));
            out.push(char::from(UPPER_HEX[usize::from(byte & 0x0F)]));
        }
    }
    out
}

/// The object keys of one scope beside the bucket (§4.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    scope: String,
}

impl Layout {
    /// The layout of `namespace` / `tenant_scope`.
    #[must_use]
    pub fn new(namespace: &str, tenant_scope: &str) -> Self {
        Self {
            scope: format!("{}/{}", path_segment(namespace), path_segment(tenant_scope)),
        }
    }

    /// The prefix holding every manifest of the scope.
    #[must_use]
    pub fn manifests_prefix(&self) -> String {
        format!("{SNAPSHOTS_DIR}/{}/", self.scope)
    }

    /// The key of the manifest sealed at `epoch`.
    #[must_use]
    pub fn manifest_key(&self, epoch: EpochKey) -> String {
        format!(
            "{SNAPSHOTS_DIR}/{}/{}/manifest.json",
            self.scope,
            epoch.to_text()
        )
    }

    /// The key of the H4 offline snapshot object sealed at `epoch`:
    /// the Parquet export of the whole projection, written beside
    /// the manifest (H4 §3 layout).
    #[must_use]
    pub fn snapshot_object_key(&self, epoch: EpochKey) -> String {
        format!(
            "{SNAPSHOTS_DIR}/{}/{}/vfs_locations-{}.parquet",
            self.scope,
            epoch.to_text(),
            epoch.to_text()
        )
    }

    /// The key of a snapshot record object.
    #[must_use]
    pub fn snapshot_key(&self, id: &SnapshotId) -> String {
        format!(
            "{RECORDS_DIR}/{}/snapshots/{}.cbor",
            self.scope,
            hex::encode(id.content_id().digest())
        )
    }

    /// The prefix holding every snapshot record object of the scope.
    #[must_use]
    pub fn snapshots_prefix(&self) -> String {
        format!("{RECORDS_DIR}/{}/snapshots/", self.scope)
    }

    /// The prefix holding every tombstone record object of the scope.
    #[must_use]
    pub fn tombstones_prefix(&self) -> String {
        format!("{RECORDS_DIR}/{}/tombstones/", self.scope)
    }

    /// The key of a tombstone record object.
    #[must_use]
    pub fn tombstone_key(&self, id: &TombstoneId) -> String {
        format!(
            "{RECORDS_DIR}/{}/tombstones/{}.cbor",
            self.scope,
            hex::encode(id.content_id().digest())
        )
    }
}

/// Which kind of signed record a manifest entry names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordKind {
    /// A complete signed sidecar snapshot.
    Snapshot,
    /// A signed location tombstone.
    Tombstone,
}

impl RecordKind {
    /// The wire token.
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::Snapshot => "snapshot",
            Self::Tombstone => "tombstone",
        }
    }

    const fn rank(self) -> u8 {
        match self {
            Self::Snapshot => 0,
            Self::Tombstone => 1,
        }
    }
}

/// One record a manifest lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestRecord {
    /// The record's envelope id, in its text form.
    pub id: String,
    /// The object key holding the record's canonical bytes.
    pub key: String,
    /// Snapshot or tombstone.
    pub kind: RecordKind,
    /// The record's fold position.
    pub order: EpochKey,
}

impl ManifestRecord {
    /// The entry for a snapshot record.
    ///
    /// # Errors
    ///
    /// [`ManifestError::Record`] when the snapshot id cannot be
    /// computed.
    pub fn for_snapshot(
        layout: &Layout,
        envelope: &SidecarEnvelopeV1,
    ) -> Result<Self, ManifestError> {
        let id = envelope
            .snapshot_id()
            .ok()
            .ok_or(ManifestError::Record("snapshot id"))?;
        Ok(Self {
            id: id.content_id().to_string(),
            key: layout.snapshot_key(&id),
            kind: RecordKind::Snapshot,
            order: EpochKey::snapshot(envelope.body.generation),
        })
    }

    /// The entry for a tombstone record.
    ///
    /// # Errors
    ///
    /// [`ManifestError::Record`] when the tombstone id cannot be
    /// computed.
    pub fn for_tombstone(
        layout: &Layout,
        tombstone: &LocationTombstoneV1,
    ) -> Result<Self, ManifestError> {
        let id = tombstone
            .tombstone_id()
            .ok()
            .ok_or(ManifestError::Record("tombstone id"))?;
        Ok(Self {
            id: id.content_id().to_string(),
            key: layout.tombstone_key(&id),
            kind: RecordKind::Tombstone,
            order: EpochKey::tombstone(tombstone.body.basis_generation, tombstone.body.sequence),
        })
    }

    fn to_json(&self) -> Json {
        let mut out = Map::new();
        out.insert("id".to_owned(), Json::from(self.id.as_str()));
        out.insert("key".to_owned(), Json::from(self.key.as_str()));
        out.insert("kind".to_owned(), Json::from(self.kind.token()));
        out.insert("order".to_owned(), self.order.to_json());
        Json::Object(out)
    }

    fn from_json(value: &Json) -> Result<Self, ManifestError> {
        let object = exact_object(value, "records[]", &["id", "key", "kind", "order"])?;
        let kind = match object.get("kind").and_then(Json::as_str) {
            Some("snapshot") => RecordKind::Snapshot,
            Some("tombstone") => RecordKind::Tombstone,
            _ => {
                return Err(ManifestError::Field {
                    field: "records.kind",
                    problem: "must be snapshot or tombstone",
                });
            }
        };
        let order = EpochKey::from_json(&object["order"])?;
        if order.rank != kind.rank() {
            return Err(ManifestError::Field {
                field: "records.order",
                problem: "rank does not match the record kind",
            });
        }
        Ok(Self {
            id: text_field(object, "id", "records.id")?,
            key: text_field(object, "key", "records.key")?,
            kind,
            order,
        })
    }
}

/// The scope cursor as the manifest carries it, with ids as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestCursor {
    /// Generation of the chain head snapshot.
    pub head_generation: u64,
    /// The chain head snapshot id, in its text form.
    pub head_snapshot_id: String,
    /// Basis generation of the last folded tombstone, if any.
    pub last_tombstone_basis: Option<u64>,
    /// Sequence of the last folded tombstone, if any.
    pub last_tombstone_sequence: Option<u64>,
}

impl ManifestCursor {
    /// The manifest form of a folded scope's cursor; `None` before
    /// any snapshot folded, since an empty generation is never
    /// sealed.
    #[must_use]
    pub fn from_cursor(cursor: &ScopeCursor) -> Option<Self> {
        Some(Self {
            head_generation: cursor.head_generation?,
            head_snapshot_id: cursor.head_snapshot_id?.content_id().to_string(),
            last_tombstone_basis: cursor.last_tombstone_basis,
            last_tombstone_sequence: cursor.last_tombstone_sequence,
        })
    }

    /// The epoch the cursor stands at: the last tombstone if one
    /// folded after the head snapshot, otherwise the head snapshot.
    #[must_use]
    pub fn epoch(&self) -> EpochKey {
        let head = EpochKey::snapshot(self.head_generation);
        match (self.last_tombstone_basis, self.last_tombstone_sequence) {
            (Some(basis), Some(sequence)) => head.max(EpochKey::tombstone(basis, sequence)),
            _ => head,
        }
    }

    fn to_json(&self) -> Json {
        let number = |value: Option<u64>| value.map_or(Json::Null, Json::from);
        let mut out = Map::new();
        out.insert(
            "head_generation".to_owned(),
            Json::from(self.head_generation),
        );
        out.insert(
            "head_snapshot_id".to_owned(),
            Json::from(self.head_snapshot_id.as_str()),
        );
        out.insert(
            "last_tombstone_basis".to_owned(),
            number(self.last_tombstone_basis),
        );
        out.insert(
            "last_tombstone_sequence".to_owned(),
            number(self.last_tombstone_sequence),
        );
        Json::Object(out)
    }

    fn from_json(value: &Json) -> Result<Self, ManifestError> {
        let object = exact_object(
            value,
            "cursor",
            &[
                "head_generation",
                "head_snapshot_id",
                "last_tombstone_basis",
                "last_tombstone_sequence",
            ],
        )?;
        let optional = |key: &str, field: &'static str| match &object[key] {
            Json::Null => Ok(None),
            other => other.as_u64().map(Some).ok_or(ManifestError::Field {
                field,
                problem: "must be an unsigned integer or null",
            }),
        };
        let last_tombstone_basis = optional("last_tombstone_basis", "cursor.last_tombstone_basis")?;
        let last_tombstone_sequence =
            optional("last_tombstone_sequence", "cursor.last_tombstone_sequence")?;
        if last_tombstone_basis.is_some() != last_tombstone_sequence.is_some() {
            return Err(ManifestError::Field {
                field: "cursor",
                problem: "tombstone basis and sequence must both be set or both null",
            });
        }
        Ok(Self {
            head_generation: object["head_generation"]
                .as_u64()
                .ok_or(ManifestError::Field {
                    field: "cursor.head_generation",
                    problem: "must be an unsigned integer",
                })?,
            head_snapshot_id: text_field(object, "head_snapshot_id", "cursor.head_snapshot_id")?,
            last_tombstone_basis,
            last_tombstone_sequence,
        })
    }
}

/// The manifest before it: its epoch and its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviousManifest {
    /// The previous manifest's epoch.
    pub epoch: EpochKey,
    /// The previous manifest's id, `"sha256:" + hex`.
    pub manifest_id: String,
}

/// A manifest without its signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestBody {
    /// The scope cursor at `epoch`.
    pub cursor: ManifestCursor,
    /// The fold position this manifest seals.
    pub epoch: EpochKey,
    /// The namespace.
    pub namespace: String,
    /// The tenant scope.
    pub tenant_scope: String,
    /// H4's offline snapshot linkage, or `None`.
    pub offline: Option<Json>,
    /// The manifest before this one; `None` for genesis.
    pub previous: Option<PreviousManifest>,
    /// Row count and digest of the whole projection at `epoch`.
    pub projection: ProjectionSummary,
    /// The records folded after `previous.epoch`, up to `epoch`, in
    /// fold order.
    pub records: Vec<ManifestRecord>,
}

impl ManifestBody {
    /// The body as JSON, without `signature`.
    #[must_use]
    pub fn to_json(&self) -> Json {
        let mut out = Map::new();
        out.insert("cursor".to_owned(), self.cursor.to_json());
        out.insert("epoch".to_owned(), Json::from(self.epoch.to_text()));
        out.insert("format".to_owned(), Json::from(MANIFEST_FORMAT));
        out.insert("namespace".to_owned(), Json::from(self.namespace.as_str()));
        out.insert(
            "offline".to_owned(),
            self.offline.clone().unwrap_or(Json::Null),
        );
        out.insert(
            "previous".to_owned(),
            self.previous.as_ref().map_or(Json::Null, |previous| {
                let mut prev = Map::new();
                prev.insert("epoch".to_owned(), Json::from(previous.epoch.to_text()));
                prev.insert(
                    "manifest_id".to_owned(),
                    Json::from(previous.manifest_id.as_str()),
                );
                Json::Object(prev)
            }),
        );
        let mut projection = Map::new();
        projection.insert(
            "digest".to_owned(),
            Json::from(self.projection.digest.as_str()),
        );
        projection.insert("rows".to_owned(), Json::from(self.projection.rows));
        out.insert("projection".to_owned(), Json::Object(projection));
        out.insert(
            "records".to_owned(),
            Json::Array(self.records.iter().map(ManifestRecord::to_json).collect()),
        );
        out.insert(
            "tenant_scope".to_owned(),
            Json::from(self.tenant_scope.as_str()),
        );
        Json::Object(out)
    }

    /// The bytes the signature covers: the domain, a zero byte, then
    /// the canonical JSON of the body without `signature`.
    #[must_use]
    pub fn signing_message(&self) -> Vec<u8> {
        let mut message = MANIFEST_FORMAT.as_bytes().to_vec();
        message.push(0);
        message.extend_from_slice(vfs_location::canonical_json(&self.to_json()).as_bytes());
        message
    }

    /// Signs the body as `signer` and returns the manifest's stored
    /// bytes: canonical JSON with `signature` included.
    #[must_use]
    pub fn sign(&self, signer: &str, key: &SigningKey) -> Vec<u8> {
        let signature = key.sign(&self.signing_message());
        let mut object = match self.to_json() {
            Json::Object(object) => object,
            _ => Map::new(),
        };
        let mut sig = Map::new();
        sig.insert(
            "key".to_owned(),
            Json::from(hex::encode(key.verifying_key().to_bytes())),
        );
        sig.insert("signer".to_owned(), Json::from(signer));
        sig.insert("suite".to_owned(), Json::from(MANIFEST_SUITE));
        sig.insert(
            "value".to_owned(),
            Json::from(hex::encode(signature.to_bytes())),
        );
        object.insert("signature".to_owned(), Json::Object(sig));
        vfs_location::canonical_json(&Json::Object(object)).into_bytes()
    }

    /// Checks the body's own shape: records in strictly increasing
    /// fold order, the last one at `epoch`, and the cursor at `epoch`.
    ///
    /// # Errors
    ///
    /// [`ManifestError::Order`] naming the first broken rule.
    pub fn check_order(&self) -> Result<(), ManifestError> {
        let Some(last) = self.records.last() else {
            return Err(ManifestError::Order("a manifest seals at least one record"));
        };
        if self
            .records
            .windows(2)
            .any(|pair| pair[0].order >= pair[1].order)
        {
            return Err(ManifestError::Order("records are not in strict fold order"));
        }
        if last.order != self.epoch {
            return Err(ManifestError::Order("the last record is not at the epoch"));
        }
        if self.cursor.epoch() != self.epoch {
            return Err(ManifestError::Order("the cursor is not at the epoch"));
        }
        if let Some(previous) = &self.previous
            && self.records[0].order <= previous.epoch
        {
            return Err(ManifestError::Order(
                "the first record does not fold after the previous epoch",
            ));
        }
        Ok(())
    }
}

/// A manifest read back from its stored bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// The signed body.
    pub body: ManifestBody,
    /// The signer label.
    pub signer: String,
    /// The Ed25519 public key that signed it.
    pub key: [u8; 32],
    /// `"sha256:" + hex(SHA-256(stored bytes))`.
    pub id: String,
}

impl Manifest {
    /// Reads stored manifest bytes: canonical JSON, this format,
    /// exactly the known fields, a valid Ed25519 signature by the key
    /// it names, and records in fold order ending at its epoch.
    ///
    /// # Errors
    ///
    /// [`ManifestError`] for the first problem found.
    pub fn read(bytes: &[u8]) -> Result<Self, ManifestError> {
        let value: Json = serde_json::from_slice(bytes)
            .ok()
            .ok_or(ManifestError::NotJson)?;
        if vfs_location::canonical_json(&value).as_bytes() != bytes {
            return Err(ManifestError::NotCanonical);
        }
        let object = exact_object(
            &value,
            "manifest",
            &[
                "cursor",
                "epoch",
                "format",
                "namespace",
                "offline",
                "previous",
                "projection",
                "records",
                "signature",
                "tenant_scope",
            ],
        )?;
        if object["format"].as_str() != Some(MANIFEST_FORMAT) {
            return Err(ManifestError::Field {
                field: "format",
                problem: "is not atlas.vfs-manifest/v1",
            });
        }
        let previous = match &object["previous"] {
            Json::Null => None,
            other => {
                let prev = exact_object(other, "previous", &["epoch", "manifest_id"])?;
                Some(PreviousManifest {
                    epoch: EpochKey::parse(&text_field(prev, "epoch", "previous.epoch")?)?,
                    manifest_id: text_field(prev, "manifest_id", "previous.manifest_id")?,
                })
            }
        };
        let projection = exact_object(&object["projection"], "projection", &["digest", "rows"])?;
        let rows = projection["rows"]
            .as_u64()
            .and_then(|rows| usize::try_from(rows).ok())
            .ok_or(ManifestError::Field {
                field: "projection.rows",
                problem: "must be an unsigned integer",
            })?;
        let records = object["records"]
            .as_array()
            .ok_or(ManifestError::Field {
                field: "records",
                problem: "must be an array",
            })?
            .iter()
            .map(ManifestRecord::from_json)
            .collect::<Result<Vec<_>, _>>()?;
        let offline = match &object["offline"] {
            Json::Null => None,
            other => Some(other.clone()),
        };
        let body = ManifestBody {
            cursor: ManifestCursor::from_json(&object["cursor"])?,
            epoch: EpochKey::parse(&text_field(object, "epoch", "epoch")?)?,
            namespace: text_field(object, "namespace", "namespace")?,
            tenant_scope: text_field(object, "tenant_scope", "tenant_scope")?,
            offline,
            previous,
            projection: ProjectionSummary {
                rows,
                digest: text_field(projection, "digest", "projection.digest")?,
            },
            records,
        };

        let signature = exact_object(
            &object["signature"],
            "signature",
            &["key", "signer", "suite", "value"],
        )?;
        if signature["suite"].as_str() != Some(MANIFEST_SUITE) {
            return Err(ManifestError::Field {
                field: "signature.suite",
                problem: "is not ed25519",
            });
        }
        let key: [u8; 32] = hex_field(signature, "key", "signature.key")?;
        let sig: [u8; 64] = hex_field(signature, "value", "signature.value")?;
        let verifies = VerifyingKey::from_bytes(&key).is_ok_and(|verifying| {
            verifying
                .verify(&body.signing_message(), &Signature::from_bytes(&sig))
                .is_ok()
        });
        if !verifies {
            return Err(ManifestError::BadSignature);
        }
        body.check_order()?;
        Ok(Self {
            signer: text_field(signature, "signer", "signature.signer")?,
            key,
            id: vfs_location::artifact_id(&value),
            body,
        })
    }
}

/// Checks a genesis-first run of manifests of one scope (§5 step 2).
///
/// The first has no `previous`, and each later one names the one
/// before it by epoch and id, in the same scope, with its records
/// folding after that epoch.
///
/// # Errors
///
/// [`ManifestError::Chain`] at the first gap, fork or mismatch, with
/// its position.
pub fn verify_chain(manifests: &[Manifest]) -> Result<(), ManifestError> {
    let Some(first) = manifests.first() else {
        return Err(ManifestError::Chain {
            position: 0,
            problem: "no manifests",
        });
    };
    if first.body.previous.is_some() {
        return Err(ManifestError::Chain {
            position: 0,
            problem: "the first manifest is not genesis",
        });
    }
    for (position, pair) in manifests.windows(2).enumerate() {
        let (before, after) = (&pair[0], &pair[1]);
        let fail = |problem| ManifestError::Chain {
            position: position + 1,
            problem,
        };
        if after.body.namespace != before.body.namespace
            || after.body.tenant_scope != before.body.tenant_scope
        {
            return Err(fail("the scope changed"));
        }
        let Some(previous) = &after.body.previous else {
            return Err(fail("a later manifest has no previous"));
        };
        if previous.epoch != before.body.epoch {
            return Err(fail("previous.epoch is not the prior manifest's epoch"));
        }
        if previous.manifest_id != before.id {
            return Err(fail("previous.manifest_id is not the prior manifest's id"));
        }
    }
    Ok(())
}

/// Why a manifest or a chain of manifests was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    /// The bytes are not JSON.
    NotJson,
    /// The bytes are JSON but not canonical.
    NotCanonical,
    /// A field is missing, unknown or malformed.
    Field {
        /// The field.
        field: &'static str,
        /// What is wrong with it.
        problem: &'static str,
    },
    /// The signature does not verify under the named key.
    BadSignature,
    /// The records or cursor break fold order.
    Order(&'static str),
    /// A record's id could not be computed.
    Record(&'static str),
    /// The chain has a gap, fork or mismatch.
    Chain {
        /// Index of the manifest where the chain broke.
        position: usize,
        /// What broke.
        problem: &'static str,
    },
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotJson => f.write_str("manifest is not JSON"),
            Self::NotCanonical => f.write_str("manifest is not canonical JSON"),
            Self::Field { field, problem } => write!(f, "manifest {field} {problem}"),
            Self::BadSignature => f.write_str("manifest signature does not verify"),
            Self::Order(problem) => write!(f, "manifest order: {problem}"),
            Self::Record(what) => write!(f, "cannot compute the {what}"),
            Self::Chain { position, problem } => {
                write!(f, "manifest chain broken at {position}: {problem}")
            }
        }
    }
}

impl std::error::Error for ManifestError {}

/// The object `value`, holding exactly `keys`.
fn exact_object<'v>(
    value: &'v Json,
    field: &'static str,
    keys: &[&str],
) -> Result<&'v Map<String, Json>, ManifestError> {
    let object = value.as_object().ok_or(ManifestError::Field {
        field,
        problem: "must be an object",
    })?;
    if object.len() != keys.len() || keys.iter().any(|key| !object.contains_key(*key)) {
        return Err(ManifestError::Field {
            field,
            problem: "has missing or unknown fields",
        });
    }
    Ok(object)
}

fn text_field(
    object: &Map<String, Json>,
    key: &str,
    field: &'static str,
) -> Result<String, ManifestError> {
    object
        .get(key)
        .and_then(Json::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or(ManifestError::Field {
            field,
            problem: "must be non-empty text",
        })
}

fn hex_field<const N: usize>(
    object: &Map<String, Json>,
    key: &str,
    field: &'static str,
) -> Result<[u8; N], ManifestError> {
    let bad = ManifestError::Field {
        field,
        problem: "must be lowercase hex of the right length",
    };
    let Some(text) = object.get(key).and_then(Json::as_str) else {
        return Err(bad);
    };
    if text.bytes().any(|b| b.is_ascii_uppercase()) {
        return Err(bad);
    }
    hex::decode(text)
        .ok()
        .and_then(|bytes| <[u8; N]>::try_from(bytes).ok())
        .ok_or(bad)
}
