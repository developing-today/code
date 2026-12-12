//! Zero-payload content-addressed blob graph object contract (`id.blob/v1`, `IDEA-0450`).
//!
//! A [`BlobObjectV1`] lives in the graph as a compact, canonical-CBOR signed
//! [`Envelope`] carrying **zero payload bytes**: it commits the payload's
//! `raw-blake3-256` [`ContentId`], exact byte length, Bao chunk log, IANA media
//! type, encryption profile, residency scope, and optional typed metadata.
//!
//! Apps follow blob versions (`id/succeeds`), computed derivatives
//! (`id/derives-from`), bounded previews (`id/thumbnail-of`), and independent
//! timed captions (`id/caption-for`) through [`BlobLineageGraph`] without
//! ingesting binary payload bytes.
//!
//! Signing follows `#6487` (*sign only what receipt would accept*): [`BlobObjectV1::sign`]
//! enforces every decidable validation rule before producing an [`Envelope`].

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ed25519_dalek::SigningKey;
use thiserror::Error;

use super::term::{ObjectRef, Term, Triple};
use super::version::{
    Admission, HeadView, RELATION_NAME_TAG, SucceedsEdge, Version, VersionDag, VersionError,
    succeeds_predicate,
};
use crate::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use crate::content_id::raw_content_id;
use crate::hash_profile::ProfileDispatch;
use crate::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use crate::signed_envelope::{
    Body, Envelope, EnvelopeError, EnvelopeId, LogicalGraphId, PayloadId, SUITE_ED25519,
};

/// Schema identifier committed inside every `id.blob/v1` canonical CBOR payload.
pub const BLOB_OBJECT_SCHEMA: &str = "id.blob/v1";

/// Signing domain for `id.blob/v1` envelopes.
pub const BLOB_OBJECT_DOMAIN: &str = "id/blob-object";

/// Default Bao chunk group log (`2^4 * 1024 = 16 KiB`, matching `iroh-blobs`).
pub const DEFAULT_BAO_CHUNK_LOG: u8 = 4;

/// Maximum permitted Bao chunk group log (`2^16 * 1024 = 64 MiB`).
pub const MAX_BAO_CHUNK_LOG: u8 = 16;

/// Maximum permitted blob byte length (`1 GiB`).
pub const MAX_BLOB_BYTE_LEN: u64 = 1 << 30;

/// Maximum length of an RFC 6838 MIME type string in bytes.
pub const MAX_MEDIA_TYPE_BYTES: usize = 128;

/// Type tag used when encoding a [`LogicalBlobId`] as a graph [`Term`].
pub const LOGICAL_BLOB_TERM_TAG: u64 = 2;

/// Relation name for `id/derives-from` lineage edges.
pub const DERIVES_FROM_NAME: &[u8] = b"id/derives-from";

/// Relation name for `id/thumbnail-of` preview edges.
pub const THUMBNAIL_OF_NAME: &[u8] = b"id/thumbnail-of";

/// Relation name for `id/caption-for` caption/transcript edges.
pub const CAPTION_FOR_NAME: &[u8] = b"id/caption-for";

/// Domain prefix for 3-tier deduplication partition keys.
const DEDUP_PARTITION_DOMAIN: &[u8] = b"id/blob-dedup-partition/v1\0";

/// The `id/derives-from` predicate [`Term`].
#[must_use]
pub fn derives_from_predicate() -> Term {
    Term::typed(RELATION_NAME_TAG, DERIVES_FROM_NAME.to_vec())
}

/// The `id/thumbnail-of` predicate [`Term`].
#[must_use]
pub fn thumbnail_of_predicate() -> Term {
    Term::typed(RELATION_NAME_TAG, THUMBNAIL_OF_NAME.to_vec())
}

/// The `id/caption-for` predicate [`Term`].
#[must_use]
pub fn caption_for_predicate() -> Term {
    Term::typed(RELATION_NAME_TAG, CAPTION_FOR_NAME.to_vec())
}

/// Stable 32-byte logical identity shared across versions of one blob.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LogicalBlobId([u8; DIGEST_BYTES]);

impl LogicalBlobId {
    /// Wrap a 32-byte logical blob identifier.
    #[must_use]
    pub const fn new(bytes: [u8; DIGEST_BYTES]) -> Self {
        Self(bytes)
    }

    /// Borrow the underlying 32-byte identifier.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; DIGEST_BYTES] {
        &self.0
    }

    /// Convert into a typed graph [`Term`] for [`VersionDag`] indexing.
    #[must_use]
    pub fn to_term(self) -> Term {
        Term::typed(LOGICAL_BLOB_TERM_TAG, self.0.to_vec())
    }
}

/// Encryption profile declared on a [`BlobObjectV1`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlobEncryptionProfile {
    /// Unencrypted bytes.
    Plaintext,
    /// Per-tenant keyed AEAD at a monotonic key epoch.
    KeyedTenantAead {
        /// Key rotation epoch.
        key_epoch: u64,
    },
    /// End-to-end group encryption at a monotonic group epoch.
    GroupE2ee {
        /// Group epoch.
        group_epoch: u64,
    },
}

impl BlobEncryptionProfile {
    /// Confidentiality strength rank (`Plaintext = 0 < KeyedTenantAead = 1 < GroupE2ee = 2`).
    #[must_use]
    pub const fn confidentiality_rank(self) -> u8 {
        match self {
            Self::Plaintext => 0,
            Self::KeyedTenantAead { .. } => 1,
            Self::GroupE2ee { .. } => 2,
        }
    }

    /// True iff `self` (derived/preview encryption) is at least as confidential
    /// as `source`, including monotonic epoch progression when both share
    /// `KeyedTenantAead` or `GroupE2ee`.
    #[must_use]
    pub const fn respects_source(self, source: Self) -> bool {
        match (self, source) {
            (
                Self::KeyedTenantAead { key_epoch: preview },
                Self::KeyedTenantAead { key_epoch: src },
            )
            | (
                Self::GroupE2ee {
                    group_epoch: preview,
                },
                Self::GroupE2ee { group_epoch: src },
            ) => preview >= src,
            _ => self.confidentiality_rank() >= source.confidentiality_rank(),
        }
    }

    /// Whether this blob is stored as plaintext.
    #[must_use]
    pub const fn is_plaintext(self) -> bool {
        matches!(self, Self::Plaintext)
    }

    fn to_cbor(self) -> Value {
        match self {
            Self::Plaintext => Value::Map(vec![(
                Value::Text("kind".to_owned()),
                Value::Text("plaintext".to_owned()),
            )]),
            Self::KeyedTenantAead { key_epoch } => Value::Map(vec![
                (
                    Value::Text("kind".to_owned()),
                    Value::Text("keyed_tenant_aead".to_owned()),
                ),
                (Value::Text("key_epoch".to_owned()), Value::UInt(key_epoch)),
            ]),
            Self::GroupE2ee { group_epoch } => Value::Map(vec![
                (
                    Value::Text("kind".to_owned()),
                    Value::Text("group_e2ee".to_owned()),
                ),
                (
                    Value::Text("group_epoch".to_owned()),
                    Value::UInt(group_epoch),
                ),
            ]),
        }
    }

    fn from_cbor(value: &Value) -> Result<Self, BlobObjectError> {
        let map = expect_map(value, "encryption")?;
        let kind = get_req_text(map, "kind", "encryption")?;
        match kind {
            "plaintext" => {
                check_allowed_keys(map, &["kind"], "encryption")?;
                Ok(Self::Plaintext)
            }
            "keyed_tenant_aead" => {
                check_allowed_keys(map, &["kind", "key_epoch"], "encryption")?;
                let key_epoch = get_req_u64(map, "key_epoch", "encryption")?;
                Ok(Self::KeyedTenantAead { key_epoch })
            }
            "group_e2ee" => {
                check_allowed_keys(map, &["kind", "group_epoch"], "encryption")?;
                let group_epoch = get_req_u64(map, "group_epoch", "encryption")?;
                Ok(Self::GroupE2ee { group_epoch })
            }
            other => Err(BlobObjectError::InvalidField {
                field: "encryption.kind",
                detail: format!("unknown encryption profile `{other}`"),
            }),
        }
    }
}

/// Residency fence declared on a [`BlobObjectV1`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlobResidencyScope {
    /// No residency restriction.
    Unscoped,
    /// Restricted to an explicit non-empty set of jurisdiction labels.
    Scoped {
        /// Allowed jurisdiction codes (e.g. `"eu-west"`, `"us-east"`).
        jurisdictions: BTreeSet<String>,
    },
}

impl BlobResidencyScope {
    /// Validate that scoped residency declares at least one well-formed
    /// non-empty jurisdiction label.
    pub fn validate(&self) -> Result<(), BlobObjectError> {
        if let Self::Scoped { jurisdictions } = self {
            if jurisdictions.is_empty() {
                return Err(BlobObjectError::InvalidField {
                    field: "residency_scope.jurisdictions",
                    detail: "scoped residency must name at least one jurisdiction".to_owned(),
                });
            }
            for j in jurisdictions {
                if !is_valid_label(j) {
                    return Err(BlobObjectError::InvalidField {
                        field: "residency_scope.jurisdictions",
                        detail: format!("invalid jurisdiction label `{j}`"),
                    });
                }
            }
        }
        Ok(())
    }

    /// True iff `self` is at least as restrictive as `source` (never relaxes a
    /// residency fence).
    #[must_use]
    pub fn respects_source(&self, source: &Self) -> bool {
        match (self, source) {
            (_, Self::Unscoped) => true,
            (Self::Unscoped, Self::Scoped { .. }) => false,
            (
                Self::Scoped {
                    jurisdictions: derived,
                },
                Self::Scoped { jurisdictions: src },
            ) => derived.is_subset(src),
        }
    }

    fn to_cbor(&self) -> Value {
        match self {
            Self::Unscoped => Value::Map(vec![(
                Value::Text("kind".to_owned()),
                Value::Text("unscoped".to_owned()),
            )]),
            Self::Scoped { jurisdictions } => Value::Map(vec![
                (
                    Value::Text("kind".to_owned()),
                    Value::Text("scoped".to_owned()),
                ),
                (
                    Value::Text("jurisdictions".to_owned()),
                    Value::Array(
                        jurisdictions
                            .iter()
                            .map(|j| Value::Text(j.clone()))
                            .collect(),
                    ),
                ),
            ]),
        }
    }

    fn from_cbor(value: &Value) -> Result<Self, BlobObjectError> {
        let map = expect_map(value, "residency_scope")?;
        let kind = get_req_text(map, "kind", "residency_scope")?;
        match kind {
            "unscoped" => {
                check_allowed_keys(map, &["kind"], "residency_scope")?;
                Ok(Self::Unscoped)
            }
            "scoped" => {
                check_allowed_keys(map, &["kind", "jurisdictions"], "residency_scope")?;
                let arr = get_req_array(map, "jurisdictions", "residency_scope")?;
                let mut jurisdictions = BTreeSet::new();
                for item in arr {
                    let Value::Text(label) = item else {
                        return Err(BlobObjectError::InvalidField {
                            field: "residency_scope.jurisdictions",
                            detail: "jurisdiction entries must be UTF-8 text".to_owned(),
                        });
                    };
                    if !jurisdictions.insert(label.clone()) {
                        return Err(BlobObjectError::InvalidField {
                            field: "residency_scope.jurisdictions",
                            detail: format!("duplicate jurisdiction `{label}`"),
                        });
                    }
                }
                Ok(Self::Scoped { jurisdictions })
            }
            other => Err(BlobObjectError::InvalidField {
                field: "residency_scope.kind",
                detail: format!("unknown residency scope `{other}`"),
            }),
        }
    }
}

/// Optional sprite-sheet grid geometry for image/video scrub previews.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpriteGrid {
    /// Grid column count (`>= 1`).
    pub columns: u32,
    /// Grid row count (`>= 1`).
    pub rows: u32,
    /// Tile width in pixels (`>= 1`).
    pub tile_width: u32,
    /// Tile height in pixels (`>= 1`).
    pub tile_height: u32,
}

impl SpriteGrid {
    fn validate(self) -> Result<(), BlobObjectError> {
        if self.columns == 0 || self.rows == 0 || self.tile_width == 0 || self.tile_height == 0 {
            return Err(BlobObjectError::InvalidField {
                field: "metadata.sprite_grid",
                detail: "sprite grid dimensions must all be > 0".to_owned(),
            });
        }
        Ok(())
    }

    fn to_cbor(self) -> Value {
        Value::Map(vec![
            (
                Value::Text("columns".to_owned()),
                Value::UInt(u64::from(self.columns)),
            ),
            (
                Value::Text("rows".to_owned()),
                Value::UInt(u64::from(self.rows)),
            ),
            (
                Value::Text("tile_height".to_owned()),
                Value::UInt(u64::from(self.tile_height)),
            ),
            (
                Value::Text("tile_width".to_owned()),
                Value::UInt(u64::from(self.tile_width)),
            ),
        ])
    }

    fn from_cbor(value: &Value) -> Result<Self, BlobObjectError> {
        let map = expect_map(value, "metadata.sprite_grid")?;
        check_allowed_keys(
            map,
            &["columns", "rows", "tile_width", "tile_height"],
            "metadata.sprite_grid",
        )?;
        Ok(Self {
            columns: get_req_u32(map, "columns", "metadata.sprite_grid")?,
            rows: get_req_u32(map, "rows", "metadata.sprite_grid")?,
            tile_width: get_req_u32(map, "tile_width", "metadata.sprite_grid")?,
            tile_height: get_req_u32(map, "tile_height", "metadata.sprite_grid")?,
        })
    }
}

/// Optional domain metadata carried on a [`BlobObjectV1`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct BlobMetadata {
    /// Media width in pixels, if applicable.
    pub width: Option<u32>,
    /// Media height in pixels, if applicable.
    pub height: Option<u32>,
    /// Media duration in milliseconds, if applicable.
    pub duration_ms: Option<u64>,
    /// Codec identifier (e.g. `"av01"`, `"opus"`), if applicable.
    pub codec: Option<String>,
    /// Sprite grid geometry for preview sheets, if applicable.
    pub sprite_grid: Option<SpriteGrid>,
    /// Optional SHA-256 export digest for external tool interop.
    pub sha256_export: Option<[u8; DIGEST_BYTES]>,
}

impl BlobMetadata {
    fn validate(&self) -> Result<(), BlobObjectError> {
        if let Some(ref codec) = self.codec
            && (codec.is_empty() || codec.len() > 64 || !codec.is_ascii())
        {
            return Err(BlobObjectError::InvalidField {
                field: "metadata.codec",
                detail: "codec must be 1..=64 ASCII bytes".to_owned(),
            });
        }
        if let Some(grid) = self.sprite_grid {
            grid.validate()?;
        }
        Ok(())
    }

    fn to_cbor(&self) -> Value {
        let mut entries = Vec::new();
        if let Some(w) = self.width {
            entries.push((Value::Text("width".to_owned()), Value::UInt(u64::from(w))));
        }
        if let Some(h) = self.height {
            entries.push((Value::Text("height".to_owned()), Value::UInt(u64::from(h))));
        }
        if let Some(d) = self.duration_ms {
            entries.push((Value::Text("duration_ms".to_owned()), Value::UInt(d)));
        }
        if let Some(ref codec) = self.codec {
            entries.push((Value::Text("codec".to_owned()), Value::Text(codec.clone())));
        }
        if let Some(grid) = self.sprite_grid {
            entries.push((Value::Text("sprite_grid".to_owned()), grid.to_cbor()));
        }
        if let Some(sha) = self.sha256_export {
            entries.push((
                Value::Text("sha256_export".to_owned()),
                Value::Bytes(sha.to_vec()),
            ));
        }
        Value::Map(entries)
    }

    fn from_cbor(value: &Value) -> Result<Self, BlobObjectError> {
        let map = expect_map(value, "metadata")?;
        check_allowed_keys(
            map,
            &[
                "width",
                "height",
                "duration_ms",
                "codec",
                "sprite_grid",
                "sha256_export",
            ],
            "metadata",
        )?;
        let width = match find_field(map, "width") {
            Some(v) => Some(expect_u32(v, "metadata.width")?),
            None => None,
        };
        let height = match find_field(map, "height") {
            Some(v) => Some(expect_u32(v, "metadata.height")?),
            None => None,
        };
        let duration_ms = match find_field(map, "duration_ms") {
            Some(v) => Some(expect_u64(v, "metadata.duration_ms")?),
            None => None,
        };
        let codec = match find_field(map, "codec") {
            Some(Value::Text(s)) => Some(s.clone()),
            Some(_) => {
                return Err(BlobObjectError::InvalidField {
                    field: "metadata.codec",
                    detail: "must be UTF-8 text".to_owned(),
                });
            }
            None => None,
        };
        let sprite_grid = match find_field(map, "sprite_grid") {
            Some(v) => Some(SpriteGrid::from_cbor(v)?),
            None => None,
        };
        let sha256_export = match find_field(map, "sha256_export") {
            Some(v) => Some(expect_bytes_32(v, "metadata.sha256_export")?),
            None => None,
        };
        Ok(Self {
            width,
            height,
            duration_ms,
            codec,
            sprite_grid,
            sha256_export,
        })
    }
}

/// Zero-payload blob metadata graph object (`id.blob/v1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobObjectV1 {
    /// Stable logical identity across versions of this blob.
    pub logical_id: LogicalBlobId,
    /// `raw-blake3-256` content address of the external immutable payload bytes.
    pub content_id: ContentId,
    /// Bao chunk-group log (`<= MAX_BAO_CHUNK_LOG`, default `4`).
    pub bao_chunk_log: u8,
    /// Exact verified byte length of the external payload (`<= MAX_BLOB_BYTE_LEN`).
    pub byte_len: u64,
    /// RFC 6838 IANA MIME type (`type/subtype`, ASCII, `<= 128` bytes).
    pub media_type: String,
    /// Encryption profile of the payload bytes.
    pub encryption: BlobEncryptionProfile,
    /// Residency scope governing where payload bytes may live.
    pub residency_scope: BlobResidencyScope,
    /// Optional domain metadata (dimensions, duration, codec, sprite grid, export hash).
    pub metadata: Option<BlobMetadata>,
}

impl BlobObjectV1 {
    /// Validate all intrinsic invariants of this blob object.
    pub fn validate(&self) -> Result<(), BlobObjectError> {
        if self.content_id.profile() != HashProfile::RawBlake3_256 {
            return Err(BlobObjectError::UnsupportedHashProfile(
                self.content_id.profile(),
            ));
        }
        if self.bao_chunk_log > MAX_BAO_CHUNK_LOG {
            return Err(BlobObjectError::InvalidField {
                field: "bao_chunk_log",
                detail: format!(
                    "bao_chunk_log {} exceeds maximum {MAX_BAO_CHUNK_LOG}",
                    self.bao_chunk_log
                ),
            });
        }
        if self.byte_len > MAX_BLOB_BYTE_LEN {
            return Err(BlobObjectError::InvalidField {
                field: "byte_len",
                detail: format!(
                    "byte_len {} exceeds maximum {MAX_BLOB_BYTE_LEN}",
                    self.byte_len
                ),
            });
        }
        validate_mime_type(&self.media_type)?;
        self.residency_scope.validate()?;
        if let Some(ref meta) = self.metadata {
            meta.validate()?;
        }
        Ok(())
    }

    /// Encode this blob object as a canonical CBOR [`Value`].
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut entries = vec![
            (
                Value::Text("schema".to_owned()),
                Value::Text(BLOB_OBJECT_SCHEMA.to_owned()),
            ),
            (
                Value::Text("logical_id".to_owned()),
                Value::Bytes(self.logical_id.0.to_vec()),
            ),
            (
                Value::Text("content_id".to_owned()),
                Value::Array(vec![
                    Value::Text(self.content_id.profile().token().to_owned()),
                    Value::Bytes(self.content_id.digest().to_vec()),
                ]),
            ),
            (
                Value::Text("bao_chunk_log".to_owned()),
                Value::UInt(u64::from(self.bao_chunk_log)),
            ),
            (
                Value::Text("byte_len".to_owned()),
                Value::UInt(self.byte_len),
            ),
            (
                Value::Text("media_type".to_owned()),
                Value::Text(self.media_type.clone()),
            ),
            (
                Value::Text("encryption".to_owned()),
                self.encryption.to_cbor(),
            ),
            (
                Value::Text("residency_scope".to_owned()),
                self.residency_scope.to_cbor(),
            ),
        ];
        if let Some(ref meta) = self.metadata {
            entries.push((Value::Text("metadata".to_owned()), meta.to_cbor()));
        }
        Value::Map(entries)
    }

    /// Encode this validated blob object to canonical CBOR payload bytes.
    pub fn payload_bytes(&self) -> Result<Vec<u8>, BlobObjectError> {
        self.validate()?;
        Ok(encode_canonical(&self.to_value())?)
    }

    /// Strictly decode and validate a [`BlobObjectV1`] from canonical CBOR bytes.
    pub fn from_payload(bytes: &[u8]) -> Result<Self, BlobObjectError> {
        let value = decode_canonical(bytes)?;
        let map = expect_map(&value, "blob_object")?;
        check_allowed_keys(
            map,
            &[
                "schema",
                "logical_id",
                "content_id",
                "bao_chunk_log",
                "byte_len",
                "media_type",
                "encryption",
                "residency_scope",
                "metadata",
            ],
            "blob_object",
        )?;

        let schema = get_req_text(map, "schema", "blob_object")?;
        if schema != BLOB_OBJECT_SCHEMA {
            return Err(BlobObjectError::UnsupportedSchema(schema.to_owned()));
        }
        let logical_id = LogicalBlobId::new(get_req_bytes_32(map, "logical_id", "blob_object")?);
        let content_id =
            parse_content_id_cbor(find_field(map, "content_id").ok_or_else(|| {
                BlobObjectError::InvalidField {
                    field: "content_id",
                    detail: "missing required field".to_owned(),
                }
            })?)?;
        let bao_u64 = get_req_u64(map, "bao_chunk_log", "blob_object")?;
        let bao_chunk_log =
            u8::try_from(bao_u64).map_err(|_err| BlobObjectError::InvalidField {
                field: "bao_chunk_log",
                detail: format!("bao_chunk_log {bao_u64} out of u8 range"),
            })?;
        let byte_len = get_req_u64(map, "byte_len", "blob_object")?;
        let media_type = get_req_text(map, "media_type", "blob_object")?.to_owned();
        let encryption =
            BlobEncryptionProfile::from_cbor(find_field(map, "encryption").ok_or_else(|| {
                BlobObjectError::InvalidField {
                    field: "encryption",
                    detail: "missing required field".to_owned(),
                }
            })?)?;
        let residency_scope = BlobResidencyScope::from_cbor(
            find_field(map, "residency_scope").ok_or_else(|| BlobObjectError::InvalidField {
                field: "residency_scope",
                detail: "missing required field".to_owned(),
            })?,
        )?;
        let metadata = match find_field(map, "metadata") {
            Some(v) => Some(BlobMetadata::from_cbor(v)?),
            None => None,
        };

        let obj = Self {
            logical_id,
            content_id,
            bao_chunk_log,
            byte_len,
            media_type,
            encryption,
            residency_scope,
            metadata,
        };
        obj.validate()?;
        Ok(obj)
    }

    /// Sign this blob object into a verified [`OpenedBlobObject`] (`#6487`
    /// compliant: validates all intrinsic rules before signing).
    pub fn sign(
        &self,
        graph: LogicalGraphId,
        context: impl Into<String>,
        signer_id: impl Into<String>,
        key: &SigningKey,
    ) -> Result<OpenedBlobObject, BlobObjectError> {
        let payload = self.payload_bytes()?;
        let payload_id =
            PayloadId::of(HashProfile::RawBlake3_256, &payload).map_err(EnvelopeError::Id)?;
        let body = Body {
            domain: BLOB_OBJECT_DOMAIN.to_owned(),
            context: context.into(),
            subject: Some(self.content_id),
            graph: Some(graph),
            predecessor: None,
            signer_id: signer_id.into(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id,
            payload_length: payload.len() as u64,
        };
        let envelope = Envelope::sign(body, payload, key)?;
        open_blob_object(envelope, &ProfileDispatch::default())
    }

    /// Verify external immutable payload bytes against `self.byte_len` and
    /// `self.content_id` (`raw-blake3-256`).
    pub fn verify_bytes(&self, raw: &[u8]) -> Result<(), BlobObjectError> {
        let actual_len = raw.len() as u64;
        if actual_len != self.byte_len {
            return Err(BlobObjectError::PayloadLengthMismatch {
                declared: self.byte_len,
                actual: actual_len,
            });
        }
        let computed = raw_content_id(raw);
        if computed != self.content_id {
            return Err(BlobObjectError::DigestMismatch);
        }
        Ok(())
    }
}

/// Verified `id.blob/v1` envelope paired with its decoded [`BlobObjectV1`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedBlobObject {
    /// Content-addressed [`EnvelopeId`] over the complete canonical signed envelope.
    pub id: EnvelopeId,
    /// Decoded and validated blob metadata payload.
    pub blob: BlobObjectV1,
    /// Verified signed envelope, retained byte-for-byte.
    pub envelope: Envelope,
}

/// Verify an [`Envelope`] under `dispatch`, check the signing domain, and
/// decode + validate its [`BlobObjectV1`] payload.
pub fn open_blob_object(
    envelope: Envelope,
    dispatch: &ProfileDispatch,
) -> Result<OpenedBlobObject, BlobObjectError> {
    if envelope.body.domain != BLOB_OBJECT_DOMAIN {
        return Err(BlobObjectError::WrongDomain(envelope.body.domain));
    }
    envelope.verify(dispatch)?;
    let blob = BlobObjectV1::from_payload(&envelope.payload)?;
    if envelope.body.subject != Some(blob.content_id) {
        return Err(BlobObjectError::InvalidField {
            field: "body.subject",
            detail: "envelope subject must match blob content_id".to_owned(),
        });
    }
    let id = envelope.id(HashProfile::RawBlake3_256)?;
    Ok(OpenedBlobObject { id, blob, envelope })
}

/// Three-tier deduplication policy (`IDEA-0450`, Track B §4.2).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlobDeduplicationTier {
    /// Full cross-world BLAKE3 deduplication on a single-user local node.
    LocalSingleUserPlaintext,
    /// Strictly partitioned `(tenant_id, jurisdiction)` deduplication for
    /// multi-tenant AEAD blobs (defeats cross-tenant COAF oracles).
    MultiTenantPartitionedAead {
        /// Tenant identifier isolating the deduplication partition.
        tenant_id: u64,
        /// Jurisdiction label within the tenant.
        jurisdiction: String,
    },
    /// Opt-in global plaintext deduplication strictly for public unscoped assets.
    PublicImmutablePlaintext,
}

impl BlobDeduplicationTier {
    /// Validate that `blob` may legally be stored under this deduplication tier.
    pub fn validate_for_blob(&self, blob: &BlobObjectV1) -> Result<(), BlobObjectError> {
        match self {
            Self::LocalSingleUserPlaintext => {
                if !blob.encryption.is_plaintext() {
                    return Err(BlobObjectError::DeduplicationPolicyViolation(
                        "local plaintext dedup tier requires Plaintext encryption profile"
                            .to_owned(),
                    ));
                }
            }
            Self::MultiTenantPartitionedAead { jurisdiction, .. } => {
                if !is_valid_label(jurisdiction) {
                    return Err(BlobObjectError::InvalidField {
                        field: "dedup_tier.jurisdiction",
                        detail: format!("invalid jurisdiction label `{jurisdiction}`"),
                    });
                }
                if blob.encryption.is_plaintext() {
                    return Err(BlobObjectError::DeduplicationPolicyViolation(
                        "multi-tenant partitioned AEAD tier refuses Plaintext blobs".to_owned(),
                    ));
                }
                if let BlobResidencyScope::Scoped { ref jurisdictions } = blob.residency_scope
                    && !jurisdictions.contains(jurisdiction)
                {
                    return Err(BlobObjectError::DeduplicationPolicyViolation(format!(
                        "partition jurisdiction `{jurisdiction}` is outside blob residency scope"
                    )));
                }
            }
            Self::PublicImmutablePlaintext => {
                if !blob.encryption.is_plaintext() {
                    return Err(BlobObjectError::DeduplicationPolicyViolation(
                        "public plaintext dedup tier refuses encrypted blobs".to_owned(),
                    ));
                }
                if blob.residency_scope != BlobResidencyScope::Unscoped {
                    return Err(BlobObjectError::DeduplicationPolicyViolation(
                        "public plaintext dedup tier refuses residency-scoped blobs".to_owned(),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Derive a domain-separated 32-byte deduplication partition key for
    /// `content_id`, proving strict cross-tenant isolation in multi-tenant mode.
    #[must_use]
    pub fn dedup_partition_key(&self, content_id: &ContentId) -> [u8; DIGEST_BYTES] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(DEDUP_PARTITION_DOMAIN);
        match self {
            Self::LocalSingleUserPlaintext => {
                hasher.update(b"local-single-user\0");
            }
            Self::MultiTenantPartitionedAead {
                tenant_id,
                jurisdiction,
            } => {
                hasher.update(b"multi-tenant-aead\0");
                hasher.update(&tenant_id.to_be_bytes());
                let j_len = u32::try_from(jurisdiction.len()).unwrap_or(u32::MAX);
                hasher.update(&j_len.to_be_bytes());
                hasher.update(jurisdiction.as_bytes());
            }
            Self::PublicImmutablePlaintext => {
                hasher.update(b"public-immutable\0");
            }
        }
        hasher.update(content_id.digest());
        *hasher.finalize().as_bytes()
    }
}

/// Typed lineage relation between two blob objects (`IDEA-0450`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlobLineageKind {
    /// `from` (predecessor v1) -> `to` (successor v2) via `id/succeeds`.
    Succeeds,
    /// `from` (derived blob) -> `to` (source blob) via `id/derives-from`.
    DerivesFrom {
        /// Identifier of the deterministic transform recipe.
        transform_recipe_id: String,
        /// Monotonic version of the transform recipe.
        transform_version: u64,
        /// Producer revision string (e.g. git/module digest).
        producer_revision: String,
    },
    /// `from` (preview blob) -> `to` (source blob) via `id/thumbnail-of`.
    ThumbnailOf {
        /// Maximum permitted byte length of the decoded/encoded preview.
        max_decode_bytes: u64,
    },
    /// `from` (caption/transcript blob) -> `to` (source blob) via `id/caption-for`.
    CaptionFor {
        /// BCP-47 / ISO language tag (e.g. `"en"`, `"es"`).
        language: String,
    },
}

/// Directed typed lineage edge between two [`BlobObjectV1`] envelopes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BlobLineageEdge {
    /// Subject envelope ID (`predecessor` for `Succeeds`; `derived`/`preview`/`caption` otherwise).
    pub from: EnvelopeId,
    /// Target envelope ID (`successor` for `Succeeds`; `source` otherwise).
    pub to: EnvelopeId,
    /// Typed relation and its parameters.
    pub kind: BlobLineageKind,
}

impl PartialOrd for BlobLineageEdge {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for BlobLineageEdge {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (
            self.from.content_id().profile().tag(),
            self.from.content_id().digest(),
            self.to.content_id().profile().tag(),
            self.to.content_id().digest(),
            &self.kind,
        )
            .cmp(&(
                other.from.content_id().profile().tag(),
                other.from.content_id().digest(),
                other.to.content_id().profile().tag(),
                other.to.content_id().digest(),
                &other.kind,
            ))
    }
}

impl BlobLineageEdge {
    /// Project this lineage edge into a graph [`Triple`].
    #[must_use]
    pub fn to_triple(&self) -> Triple {
        let predicate = match self.kind {
            BlobLineageKind::Succeeds => succeeds_predicate(),
            BlobLineageKind::DerivesFrom { .. } => derives_from_predicate(),
            BlobLineageKind::ThumbnailOf { .. } => thumbnail_of_predicate(),
            BlobLineageKind::CaptionFor { .. } => caption_for_predicate(),
        };
        Triple::new(
            Term::Object(ObjectRef::Envelope(self.from)),
            predicate,
            Term::Object(ObjectRef::Envelope(self.to)),
        )
    }

    /// Encode this lineage edge into deterministic canonical CBOR bytes.
    pub fn to_cbor_bytes(&self) -> Result<Vec<u8>, BlobObjectError> {
        let mut entries = vec![
            (
                Value::Text("from".to_owned()),
                Value::Bytes(self.from.content_id().digest().to_vec()),
            ),
            (
                Value::Text("to".to_owned()),
                Value::Bytes(self.to.content_id().digest().to_vec()),
            ),
        ];
        match &self.kind {
            BlobLineageKind::Succeeds => {
                entries.push((
                    Value::Text("kind".to_owned()),
                    Value::Text("succeeds".to_owned()),
                ));
            }
            BlobLineageKind::DerivesFrom {
                transform_recipe_id,
                transform_version,
                producer_revision,
            } => {
                entries.push((
                    Value::Text("kind".to_owned()),
                    Value::Text("derives_from".to_owned()),
                ));
                entries.push((
                    Value::Text("transform_recipe_id".to_owned()),
                    Value::Text(transform_recipe_id.clone()),
                ));
                entries.push((
                    Value::Text("transform_version".to_owned()),
                    Value::UInt(*transform_version),
                ));
                entries.push((
                    Value::Text("producer_revision".to_owned()),
                    Value::Text(producer_revision.clone()),
                ));
            }
            BlobLineageKind::ThumbnailOf { max_decode_bytes } => {
                entries.push((
                    Value::Text("kind".to_owned()),
                    Value::Text("thumbnail_of".to_owned()),
                ));
                entries.push((
                    Value::Text("max_decode_bytes".to_owned()),
                    Value::UInt(*max_decode_bytes),
                ));
            }
            BlobLineageKind::CaptionFor { language } => {
                entries.push((
                    Value::Text("kind".to_owned()),
                    Value::Text("caption_for".to_owned()),
                ));
                entries.push((
                    Value::Text("language".to_owned()),
                    Value::Text(language.clone()),
                ));
            }
        }
        Ok(encode_canonical(&Value::Map(entries))?)
    }

    /// Decode a [`BlobLineageEdge`] from canonical CBOR bytes.
    pub fn from_cbor_bytes(bytes: &[u8]) -> Result<Self, BlobObjectError> {
        let value = decode_canonical(bytes)?;
        let map = expect_map(&value, "blob_lineage_edge")?;
        let from_digest = get_req_bytes_32(map, "from", "blob_lineage_edge")?;
        let to_digest = get_req_bytes_32(map, "to", "blob_lineage_edge")?;
        let from =
            EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, from_digest));
        let to = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, to_digest));
        let kind_str = get_req_text(map, "kind", "blob_lineage_edge")?;
        let kind = match kind_str {
            "succeeds" => {
                check_allowed_keys(map, &["from", "to", "kind"], "blob_lineage_edge")?;
                BlobLineageKind::Succeeds
            }
            "derives_from" => {
                check_allowed_keys(
                    map,
                    &[
                        "from",
                        "to",
                        "kind",
                        "transform_recipe_id",
                        "transform_version",
                        "producer_revision",
                    ],
                    "blob_lineage_edge",
                )?;
                BlobLineageKind::DerivesFrom {
                    transform_recipe_id: get_req_text(
                        map,
                        "transform_recipe_id",
                        "blob_lineage_edge",
                    )?
                    .to_owned(),
                    transform_version: get_req_u64(map, "transform_version", "blob_lineage_edge")?,
                    producer_revision: get_req_text(map, "producer_revision", "blob_lineage_edge")?
                        .to_owned(),
                }
            }
            "thumbnail_of" => {
                check_allowed_keys(
                    map,
                    &["from", "to", "kind", "max_decode_bytes"],
                    "blob_lineage_edge",
                )?;
                BlobLineageKind::ThumbnailOf {
                    max_decode_bytes: get_req_u64(map, "max_decode_bytes", "blob_lineage_edge")?,
                }
            }
            "caption_for" => {
                check_allowed_keys(
                    map,
                    &["from", "to", "kind", "language"],
                    "blob_lineage_edge",
                )?;
                BlobLineageKind::CaptionFor {
                    language: get_req_text(map, "language", "blob_lineage_edge")?.to_owned(),
                }
            }
            other => {
                return Err(BlobObjectError::InvalidField {
                    field: "blob_lineage_edge.kind",
                    detail: format!("unknown lineage kind `{other}`"),
                });
            }
        };
        Ok(Self { from, to, kind })
    }
}

/// In-memory typed lineage graph over verified [`BlobObjectV1`] envelopes.
///
/// Composes [`VersionDag`] for `id/succeeds` version DAG semantics alongside
/// validated `id/derives-from`, `id/thumbnail-of`, and `id/caption-for` edges.
#[derive(Clone, Debug, Default)]
pub struct BlobLineageGraph {
    blobs: BTreeMap<[u8; DIGEST_BYTES], (EnvelopeId, BlobObjectV1)>,
    version_dag: VersionDag,
    /// `source_digest -> set of edges pointing to source`.
    derivatives_by_source: BTreeMap<[u8; DIGEST_BYTES], Vec<BlobLineageEdge>>,
    /// Forward derivation adjacency `from_digest -> to_digest` for cycle detection.
    derives_forward: BTreeMap<[u8; DIGEST_BYTES], BTreeSet<[u8; DIGEST_BYTES]>>,
    thumbnails_by_source: BTreeMap<[u8; DIGEST_BYTES], Vec<BlobLineageEdge>>,
    captions_by_source: BTreeMap<[u8; DIGEST_BYTES], Vec<BlobLineageEdge>>,
}

impl BlobLineageGraph {
    /// Create an empty blob lineage graph.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a verified [`OpenedBlobObject`] (metadata only; no payload bytes
    /// required). Idempotent when called repeatedly with the same object.
    pub fn register(&mut self, opened: &OpenedBlobObject) -> Result<(), BlobObjectError> {
        opened.blob.validate()?;
        let key = *opened.id.content_id().digest();
        if let Some((_, existing)) = self.blobs.get(&key) {
            if *existing != opened.blob {
                return Err(BlobObjectError::ConflictingBlob(opened.id));
            }
            return Ok(());
        }
        let version = Version {
            id: ObjectRef::Envelope(opened.id),
            logical_object: opened.blob.logical_id.to_term(),
            schema: 1,
        };
        let _ = self.version_dag.add_version(version)?;
        self.blobs.insert(key, (opened.id, opened.blob.clone()));
        Ok(())
    }

    /// Look up a registered blob object by its [`EnvelopeId`].
    #[must_use]
    pub fn get(&self, id: &EnvelopeId) -> Option<&BlobObjectV1> {
        self.blobs
            .get(id.content_id().digest())
            .map(|(_, blob)| blob)
    }

    /// Admit a typed [`BlobLineageEdge`] after validating all structural,
    /// acyclicity, ceiling, and inherited-authority invariants.
    pub fn add_edge(&mut self, edge: BlobLineageEdge) -> Result<(), BlobObjectError> {
        if edge.from == edge.to {
            return Err(BlobObjectError::SelfEdge);
        }
        let from_key = *edge.from.content_id().digest();
        let to_key = *edge.to.content_id().digest();

        let from_blob = self
            .blobs
            .get(&from_key)
            .map(|(_, b)| b.clone())
            .ok_or(BlobObjectError::UnknownBlob(edge.from))?;
        let to_blob = self
            .blobs
            .get(&to_key)
            .map(|(_, b)| b.clone())
            .ok_or(BlobObjectError::UnknownBlob(edge.to))?;

        match &edge.kind {
            BlobLineageKind::Succeeds => {
                if from_blob.logical_id != to_blob.logical_id {
                    return Err(BlobObjectError::Version(VersionError::WrongLogicalObject));
                }
                if !media_types_compatible(&from_blob.media_type, &to_blob.media_type) {
                    return Err(BlobObjectError::IncompatibleMediaType {
                        from: from_blob.media_type,
                        to: to_blob.media_type,
                    });
                }
                let succeeds =
                    SucceedsEdge::new(ObjectRef::Envelope(edge.from), ObjectRef::Envelope(edge.to));
                match self.version_dag.admit(succeeds)? {
                    Admission::Accepted | Admission::Pending { .. } => Ok(()),
                }
            }
            BlobLineageKind::DerivesFrom {
                transform_recipe_id,
                producer_revision,
                ..
            } => {
                if transform_recipe_id.trim().is_empty() {
                    return Err(BlobObjectError::InvalidField {
                        field: "transform_recipe_id",
                        detail: "must not be empty".to_owned(),
                    });
                }
                if producer_revision.trim().is_empty() {
                    return Err(BlobObjectError::InvalidField {
                        field: "producer_revision",
                        detail: "must not be empty".to_owned(),
                    });
                }
                if self.reaches_derives(to_key, from_key) {
                    return Err(BlobObjectError::LineageCycle);
                }
                self.derives_forward
                    .entry(from_key)
                    .or_default()
                    .insert(to_key);
                let list = self.derivatives_by_source.entry(to_key).or_default();
                if !list.contains(&edge) {
                    list.push(edge);
                    list.sort();
                }
                Ok(())
            }
            BlobLineageKind::ThumbnailOf { max_decode_bytes } => {
                if *max_decode_bytes == 0 {
                    return Err(BlobObjectError::InvalidField {
                        field: "max_decode_bytes",
                        detail: "must be > 0".to_owned(),
                    });
                }
                if from_blob.byte_len > *max_decode_bytes {
                    return Err(BlobObjectError::ThumbnailCeilingExceeded {
                        preview_bytes: from_blob.byte_len,
                        limit_bytes: *max_decode_bytes,
                    });
                }
                if from_blob.byte_len > to_blob.byte_len {
                    return Err(BlobObjectError::ThumbnailCeilingExceeded {
                        preview_bytes: from_blob.byte_len,
                        limit_bytes: to_blob.byte_len,
                    });
                }
                if !from_blob.encryption.respects_source(to_blob.encryption) {
                    return Err(BlobObjectError::ThumbnailAuthorityRelaxation(
                        "thumbnail encryption profile or key/group epoch cannot be weaker than source"
                            .to_owned(),
                    ));
                }
                if !from_blob
                    .residency_scope
                    .respects_source(&to_blob.residency_scope)
                {
                    return Err(BlobObjectError::ThumbnailAuthorityRelaxation(
                        "thumbnail residency scope cannot relax source jurisdiction fence"
                            .to_owned(),
                    ));
                }
                if self.reaches_derives(to_key, from_key) {
                    return Err(BlobObjectError::LineageCycle);
                }
                self.derives_forward
                    .entry(from_key)
                    .or_default()
                    .insert(to_key);
                let list = self.thumbnails_by_source.entry(to_key).or_default();
                if !list.contains(&edge) {
                    list.push(edge);
                    list.sort();
                }
                Ok(())
            }
            BlobLineageKind::CaptionFor { language } => {
                if !is_valid_label(language) {
                    return Err(BlobObjectError::InvalidField {
                        field: "caption.language",
                        detail: format!("invalid language tag `{language}`"),
                    });
                }
                let list = self.captions_by_source.entry(to_key).or_default();
                if !list.contains(&edge) {
                    list.push(edge);
                    list.sort();
                }
                Ok(())
            }
        }
    }

    /// Return every known version envelope ID of `logical_id`, in deterministic order.
    #[must_use]
    pub fn versions_of(&self, logical_id: LogicalBlobId) -> Vec<EnvelopeId> {
        self.blobs
            .values()
            .filter(|(_, blob)| blob.logical_id == logical_id)
            .map(|(id, _)| *id)
            .collect()
    }

    /// Return current heads of `logical_id` (versions with no accepted `id/succeeds` successor).
    #[must_use]
    pub fn heads(&self, logical_id: LogicalBlobId) -> Vec<EnvelopeId> {
        self.version_dag
            .heads(&logical_id.to_term())
            .into_iter()
            .filter_map(|obj| match obj {
                ObjectRef::Envelope(id) => Some(id),
                ObjectRef::Content(_) => None,
            })
            .collect()
    }

    /// Return the [`HeadView`] of `logical_id` under an optional verified owner selection.
    #[must_use]
    pub fn head_view(
        &self,
        logical_id: LogicalBlobId,
        owner_selection: Option<&EnvelopeId>,
    ) -> HeadView {
        let sel = owner_selection.map(|id| ObjectRef::Envelope(*id));
        self.version_dag
            .head_view(&logical_id.to_term(), sel.as_ref())
    }

    /// Return every predecessor version reachable backwards via `id/succeeds` from `id`.
    #[must_use]
    pub fn ancestors(&self, id: &EnvelopeId) -> Vec<EnvelopeId> {
        self.version_dag
            .ancestors(&ObjectRef::Envelope(*id))
            .into_iter()
            .filter_map(|obj| match obj {
                ObjectRef::Envelope(eid) => Some(eid),
                ObjectRef::Content(_) => None,
            })
            .collect()
    }

    /// Return all `id/derives-from` edges targeting `source`.
    #[must_use]
    pub fn derivatives_of(&self, source: &EnvelopeId) -> Vec<BlobLineageEdge> {
        self.derivatives_by_source
            .get(source.content_id().digest())
            .cloned()
            .unwrap_or_default()
    }

    /// Return all `id/thumbnail-of` edges targeting `source`.
    #[must_use]
    pub fn thumbnails_of(&self, source: &EnvelopeId) -> Vec<BlobLineageEdge> {
        self.thumbnails_by_source
            .get(source.content_id().digest())
            .cloned()
            .unwrap_or_default()
    }

    /// Return all `id/caption-for` edges targeting `source`.
    #[must_use]
    pub fn captions_of(&self, source: &EnvelopeId) -> Vec<BlobLineageEdge> {
        self.captions_by_source
            .get(source.content_id().digest())
            .cloned()
            .unwrap_or_default()
    }

    fn reaches_derives(&self, start: [u8; DIGEST_BYTES], target: [u8; DIGEST_BYTES]) -> bool {
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        visited.insert(start);
        queue.push_back(start);
        while let Some(cur) = queue.pop_front() {
            if cur == target {
                return true;
            }
            if let Some(nexts) = self.derives_forward.get(&cur) {
                for next in nexts {
                    if visited.insert(*next) {
                        queue.push_back(*next);
                    }
                }
            }
        }
        false
    }
}

/// Typed error for `id.blob/v1` encoding, verification, deduplication, and lineage.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum BlobObjectError {
    /// Canonical CBOR decoding or encoding failed.
    #[error("blob object CBOR error: {0}")]
    Cbor(#[from] CborError),
    /// Signed envelope validation or signing failed.
    #[error("blob object envelope error: {0}")]
    Envelope(#[from] EnvelopeError),
    /// Version DAG rule violated.
    #[error("blob version DAG error: {0}")]
    Version(#[from] VersionError),
    /// Unsupported payload schema string.
    #[error("unsupported blob object schema `{0}` (expected `{BLOB_OBJECT_SCHEMA}`)")]
    UnsupportedSchema(String),
    /// Envelope signing domain was not [`BLOB_OBJECT_DOMAIN`].
    #[error("wrong blob object signing domain `{0}`")]
    WrongDomain(String),
    /// Content ID used a hash profile other than `raw-blake3-256`.
    #[error("unsupported content hash profile {0} (expected raw-blake3-256)")]
    UnsupportedHashProfile(HashProfile),
    /// Field missing, unknown, out of bounds, or malformed.
    #[error("invalid blob object field `{field}`: {detail}")]
    InvalidField {
        /// Field name.
        field: &'static str,
        /// Problem description.
        detail: String,
    },
    /// External payload bytes length disagreed with `byte_len`.
    #[error("blob payload length mismatch: declared {declared}, actual {actual}")]
    PayloadLengthMismatch {
        /// Declared `byte_len`.
        declared: u64,
        /// Actual byte slice length.
        actual: u64,
    },
    /// External payload bytes BLAKE3 digest disagreed with `content_id`.
    #[error("blob payload digest mismatch")]
    DigestMismatch,
    /// Deduplication tier is incompatible with the blob's encryption or residency.
    #[error("deduplication policy violation: {0}")]
    DeduplicationPolicyViolation(String),
    /// Lineage edge referenced an unregistered blob envelope.
    #[error("unknown blob envelope in lineage edge: {0:?}")]
    UnknownBlob(EnvelopeId),
    /// Same envelope ID registered with conflicting payload contents.
    #[error("conflicting blob metadata for envelope {0:?}")]
    ConflictingBlob(EnvelopeId),
    /// Lineage edge linked an envelope to itself.
    #[error("lineage edge cannot reference itself")]
    SelfEdge,
    /// Lineage edge would introduce a cycle.
    #[error("lineage edge would introduce a cycle")]
    LineageCycle,
    /// `id/succeeds` linked blobs with incompatible top-level media types.
    #[error("incompatible media types across succeeds edge: `{from}` -> `{to}`")]
    IncompatibleMediaType {
        /// Predecessor media type.
        from: String,
        /// Successor media type.
        to: String,
    },
    /// `id/thumbnail-of` preview exceeded decode ceiling or source byte length.
    #[error("thumbnail size {preview_bytes} exceeds limit {limit_bytes}")]
    ThumbnailCeilingExceeded {
        /// Preview byte length.
        preview_bytes: u64,
        /// Enforced limit.
        limit_bytes: u64,
    },
    /// `id/thumbnail-of` attempted to relax source encryption or residency scope.
    #[error("thumbnail authority relaxation refused: {0}")]
    ThumbnailAuthorityRelaxation(String),
}

impl BlobObjectError {
    /// Stable machine-readable error class.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Cbor(_) | Self::InvalidField { .. } | Self::WrongDomain(_) => "malformed",
            Self::Envelope(err) => err.class(),
            Self::Version(err) => err.class(),
            Self::UnsupportedSchema(_) | Self::UnsupportedHashProfile(_) => "unsupported",
            Self::PayloadLengthMismatch { .. } => "payload_length",
            Self::DigestMismatch => "digest_mismatch",
            Self::DeduplicationPolicyViolation(_) => "dedup_policy",
            Self::UnknownBlob(_) => "unknown_blob",
            Self::ConflictingBlob(_) => "conflict",
            Self::SelfEdge => "self_edge",
            Self::LineageCycle => "lineage_cycle",
            Self::IncompatibleMediaType { .. } => "incompatible_media_type",
            Self::ThumbnailCeilingExceeded { .. } => "thumbnail_ceiling",
            Self::ThumbnailAuthorityRelaxation(_) => "authority_relaxation",
        }
    }
}

// ---------------------------------------------------------------------------
// Internal validation & canonical CBOR helpers
// ---------------------------------------------------------------------------

fn validate_mime_type(mime: &str) -> Result<(), BlobObjectError> {
    if mime.is_empty() || mime.len() > MAX_MEDIA_TYPE_BYTES {
        return Err(BlobObjectError::InvalidField {
            field: "media_type",
            detail: format!("media_type length must be 1..={MAX_MEDIA_TYPE_BYTES}"),
        });
    }
    let Some((top, sub)) = mime.split_once('/') else {
        return Err(BlobObjectError::InvalidField {
            field: "media_type",
            detail: "media_type must have `type/subtype` form".to_owned(),
        });
    };
    if top.is_empty() || sub.is_empty() || sub.contains('/') {
        return Err(BlobObjectError::InvalidField {
            field: "media_type",
            detail: "media_type must contain exactly one `/` separating non-empty tokens"
                .to_owned(),
        });
    }
    if !is_mime_token(top) || !is_mime_token(sub) {
        return Err(BlobObjectError::InvalidField {
            field: "media_type",
            detail: format!("media_type `{mime}` contains disallowed characters"),
        });
    }
    Ok(())
}

fn is_mime_token(part: &str) -> bool {
    part.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'+' | b'_'))
}

fn media_types_compatible(from: &str, to: &str) -> bool {
    if from.eq_ignore_ascii_case(to) {
        return true;
    }
    match (from.split_once('/'), to.split_once('/')) {
        (Some((t1, _)), Some((t2, _))) => t1.eq_ignore_ascii_case(t2),
        _ => false,
    }
}

fn is_valid_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 64
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn expect_map<'a>(
    value: &'a Value,
    ctx: &'static str,
) -> Result<&'a [(Value, Value)], BlobObjectError> {
    match value {
        Value::Map(entries) => Ok(entries.as_slice()),
        _ => Err(BlobObjectError::InvalidField {
            field: ctx,
            detail: "expected CBOR map".to_owned(),
        }),
    }
}

fn check_allowed_keys(
    map: &[(Value, Value)],
    allowed: &[&str],
    ctx: &'static str,
) -> Result<(), BlobObjectError> {
    for (k, _) in map {
        let Value::Text(name) = k else {
            return Err(BlobObjectError::InvalidField {
                field: ctx,
                detail: "map keys must be UTF-8 text".to_owned(),
            });
        };
        if !allowed.contains(&name.as_str()) {
            return Err(BlobObjectError::Cbor(CborError::UnknownCriticalField {
                field: name.clone(),
            }));
        }
    }
    Ok(())
}

fn find_field<'a>(map: &'a [(Value, Value)], key: &str) -> Option<&'a Value> {
    map.iter().find_map(|(k, v)| match k {
        Value::Text(name) if name == key => Some(v),
        _ => None,
    })
}

fn get_req_text<'a>(
    map: &'a [(Value, Value)],
    key: &'static str,
    _ctx: &'static str,
) -> Result<&'a str, BlobObjectError> {
    match find_field(map, key) {
        Some(Value::Text(s)) => Ok(s.as_str()),
        Some(_) => Err(BlobObjectError::InvalidField {
            field: key,
            detail: "expected UTF-8 text".to_owned(),
        }),
        None => Err(BlobObjectError::InvalidField {
            field: key,
            detail: "missing required field".to_owned(),
        }),
    }
}

fn get_req_u64(
    map: &[(Value, Value)],
    key: &'static str,
    _ctx: &'static str,
) -> Result<u64, BlobObjectError> {
    match find_field(map, key) {
        Some(v) => expect_u64(v, key),
        None => Err(BlobObjectError::InvalidField {
            field: key,
            detail: "missing required field".to_owned(),
        }),
    }
}

fn get_req_u32(
    map: &[(Value, Value)],
    key: &'static str,
    _ctx: &'static str,
) -> Result<u32, BlobObjectError> {
    match find_field(map, key) {
        Some(v) => expect_u32(v, key),
        None => Err(BlobObjectError::InvalidField {
            field: key,
            detail: "missing required field".to_owned(),
        }),
    }
}

fn get_req_array<'a>(
    map: &'a [(Value, Value)],
    key: &'static str,
    _ctx: &'static str,
) -> Result<&'a [Value], BlobObjectError> {
    match find_field(map, key) {
        Some(Value::Array(items)) => Ok(items.as_slice()),
        Some(_) => Err(BlobObjectError::InvalidField {
            field: key,
            detail: "expected CBOR array".to_owned(),
        }),
        None => Err(BlobObjectError::InvalidField {
            field: key,
            detail: "missing required field".to_owned(),
        }),
    }
}

fn get_req_bytes_32(
    map: &[(Value, Value)],
    key: &'static str,
    _ctx: &'static str,
) -> Result<[u8; DIGEST_BYTES], BlobObjectError> {
    match find_field(map, key) {
        Some(v) => expect_bytes_32(v, key),
        None => Err(BlobObjectError::InvalidField {
            field: key,
            detail: "missing required field".to_owned(),
        }),
    }
}

fn expect_u64(value: &Value, field: &'static str) -> Result<u64, BlobObjectError> {
    match value {
        Value::UInt(n) => Ok(*n),
        _ => Err(BlobObjectError::InvalidField {
            field,
            detail: "expected unsigned integer".to_owned(),
        }),
    }
}

fn expect_u32(value: &Value, field: &'static str) -> Result<u32, BlobObjectError> {
    let n = expect_u64(value, field)?;
    u32::try_from(n).map_err(|_err| BlobObjectError::InvalidField {
        field,
        detail: format!("integer {n} out of u32 range"),
    })
}

fn expect_bytes_32(
    value: &Value,
    field: &'static str,
) -> Result<[u8; DIGEST_BYTES], BlobObjectError> {
    match value {
        Value::Bytes(bytes) => <[u8; DIGEST_BYTES]>::try_from(bytes.as_slice()).map_err(|_err| {
            BlobObjectError::InvalidField {
                field,
                detail: format!("expected {DIGEST_BYTES} bytes, got {}", bytes.len()),
            }
        }),
        _ => Err(BlobObjectError::InvalidField {
            field,
            detail: "expected byte string".to_owned(),
        }),
    }
}

fn parse_content_id_cbor(value: &Value) -> Result<ContentId, BlobObjectError> {
    let Value::Array(items) = value else {
        return Err(BlobObjectError::InvalidField {
            field: "content_id",
            detail: "expected 2-element CBOR array [profile, digest]".to_owned(),
        });
    };
    if items.len() != 2 {
        return Err(BlobObjectError::InvalidField {
            field: "content_id",
            detail: format!("expected 2 elements, got {}", items.len()),
        });
    }
    let Value::Text(profile_str) = &items[0] else {
        return Err(BlobObjectError::InvalidField {
            field: "content_id.profile",
            detail: "profile must be UTF-8 text".to_owned(),
        });
    };
    let profile =
        HashProfile::from_token(profile_str).ok_or_else(|| BlobObjectError::InvalidField {
            field: "content_id.profile",
            detail: format!("unknown hash profile `{profile_str}`"),
        })?;
    if profile != HashProfile::RawBlake3_256 {
        return Err(BlobObjectError::UnsupportedHashProfile(profile));
    }
    let digest = expect_bytes_32(&items[1], "content_id.digest")?;
    Ok(ContentId::new(profile, digest))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn test_key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn make_blob(logical: u8, bytes: &[u8], media_type: &str) -> BlobObjectV1 {
        BlobObjectV1 {
            logical_id: LogicalBlobId::new([logical; 32]),
            content_id: raw_content_id(bytes),
            bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
            byte_len: bytes.len() as u64,
            media_type: media_type.to_owned(),
            encryption: BlobEncryptionProfile::Plaintext,
            residency_scope: BlobResidencyScope::Unscoped,
            metadata: None,
        }
    }

    #[test]
    fn sign_open_and_verify_bytes_including_zero_byte_blob() {
        let key = test_key(1);
        let graph = LogicalGraphId::new([9u8; 32]);

        let empty_blob = make_blob(1, &[], "application/octet-stream");
        let opened = empty_blob.sign(graph, "test", "alice", &key).unwrap();
        assert_eq!(opened.blob, empty_blob);
        opened.blob.verify_bytes(&[]).unwrap();
        assert!(matches!(
            opened.blob.verify_bytes(&[0]),
            Err(BlobObjectError::PayloadLengthMismatch { .. })
        ));

        let payload = b"hello world blob payload";
        let blob = make_blob(2, payload, "text/plain");
        let opened2 = blob.sign(graph, "test", "alice", &key).unwrap();
        opened2.blob.verify_bytes(payload).unwrap();
        let mut tampered = payload.to_vec();
        tampered[0] ^= 0x01;
        assert!(matches!(
            opened2.blob.verify_bytes(&tampered),
            Err(BlobObjectError::DigestMismatch)
        ));
    }

    #[test]
    fn rejects_invalid_mime_bao_log_and_unknown_cbor_fields() {
        let key = test_key(2);
        let graph = LogicalGraphId::new([1u8; 32]);

        for bad_mime in ["", "text", "text/plain/extra", "text/ bad", "text/\nplain"] {
            let blob = make_blob(1, b"x", bad_mime);
            assert!(blob.sign(graph, "ctx", "a", &key).is_err());
        }

        let mut bad_bao = make_blob(1, b"x", "text/plain");
        bad_bao.bao_chunk_log = MAX_BAO_CHUNK_LOG + 1;
        assert!(bad_bao.sign(graph, "ctx", "a", &key).is_err());

        // Inject an unknown critical field into canonical CBOR.
        let mut val = make_blob(1, b"x", "text/plain").to_value();
        if let Value::Map(ref mut entries) = val {
            entries.push((Value::Text("extra_field".to_owned()), Value::Bool(true)));
        }
        let encoded = encode_canonical(&val).unwrap();
        assert!(matches!(
            BlobObjectV1::from_payload(&encoded),
            Err(BlobObjectError::Cbor(
                CborError::UnknownCriticalField { .. }
            ))
        ));
    }

    #[test]
    fn lineage_graph_version_branches_cycles_and_thumbnail_authority() {
        let key = test_key(3);
        let graph = LogicalGraphId::new([2u8; 32]);

        let v1 = make_blob(10, b"version 1 full image bytes!", "image/png")
            .sign(graph, "ctx", "a", &key)
            .unwrap();
        let v2a = make_blob(10, b"version 2a full image bytes!", "image/png")
            .sign(graph, "ctx", "a", &key)
            .unwrap();
        let v2b = make_blob(10, b"version 2b full image bytes!", "image/png")
            .sign(graph, "ctx", "a", &key)
            .unwrap();
        let other = make_blob(99, b"other logical object", "image/png")
            .sign(graph, "ctx", "a", &key)
            .unwrap();

        let mut g = BlobLineageGraph::new();
        for obj in [&v1, &v2a, &v2b, &other] {
            g.register(obj).unwrap();
        }
        g.add_edge(BlobLineageEdge {
            from: v1.id,
            to: v2a.id,
            kind: BlobLineageKind::Succeeds,
        })
        .unwrap();
        g.add_edge(BlobLineageEdge {
            from: v1.id,
            to: v2b.id,
            kind: BlobLineageKind::Succeeds,
        })
        .unwrap();

        // Concurrent branches preserved, explicit owner selection works.
        assert!(matches!(
            g.head_view(LogicalBlobId::new([10; 32]), None),
            HeadView::Branches(ref heads) if heads.len() == 2
        ));
        assert!(matches!(
            g.head_view(LogicalBlobId::new([10; 32]), Some(&v2a.id)),
            HeadView::Selected { .. }
        ));

        // Cycle and cross-logical succeeds rejected.
        assert!(matches!(
            g.add_edge(BlobLineageEdge {
                from: v2a.id,
                to: v1.id,
                kind: BlobLineageKind::Succeeds,
            }),
            Err(BlobObjectError::Version(VersionError::LineageCycle))
        ));
        assert!(matches!(
            g.add_edge(BlobLineageEdge {
                from: v1.id,
                to: other.id,
                kind: BlobLineageKind::Succeeds,
            }),
            Err(BlobObjectError::Version(VersionError::WrongLogicalObject))
        ));

        // Thumbnail authority enforcement: encrypted + EU-scoped source.
        let mut secret_src = make_blob(
            20,
            b"very large confidential raw payload bytes",
            "image/png",
        );
        secret_src.encryption = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 };
        secret_src.residency_scope = BlobResidencyScope::Scoped {
            jurisdictions: BTreeSet::from(["eu-west".to_owned()]),
        };
        let src_opened = secret_src.sign(graph, "ctx", "a", &key).unwrap();
        g.register(&src_opened).unwrap();

        // Plaintext thumbnail of encrypted source -> refused!
        let plain_thumb = make_blob(21, b"tiny", "image/webp")
            .sign(graph, "ctx", "a", &key)
            .unwrap();
        g.register(&plain_thumb).unwrap();
        assert!(matches!(
            g.add_edge(BlobLineageEdge {
                from: plain_thumb.id,
                to: src_opened.id,
                kind: BlobLineageKind::ThumbnailOf {
                    max_decode_bytes: 1024,
                },
            }),
            Err(BlobObjectError::ThumbnailAuthorityRelaxation(_))
        ));

        // Properly encrypted + same jurisdiction + within byte ceiling -> admitted!
        let mut ok_thumb = make_blob(22, b"tiny", "image/webp");
        ok_thumb.encryption = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 };
        ok_thumb.residency_scope = BlobResidencyScope::Scoped {
            jurisdictions: BTreeSet::from(["eu-west".to_owned()]),
        };
        let ok_thumb_opened = ok_thumb.sign(graph, "ctx", "a", &key).unwrap();
        g.register(&ok_thumb_opened).unwrap();
        g.add_edge(BlobLineageEdge {
            from: ok_thumb_opened.id,
            to: src_opened.id,
            kind: BlobLineageKind::ThumbnailOf {
                max_decode_bytes: 1024,
            },
        })
        .unwrap();
        assert_eq!(g.thumbnails_of(&src_opened.id).len(), 1);
    }

    #[test]
    fn three_tier_dedup_isolates_tenants_and_guards_public_tier() {
        let cid = raw_content_id(b"shared plaintext bytes");
        let t1 = BlobDeduplicationTier::MultiTenantPartitionedAead {
            tenant_id: 1,
            jurisdiction: "eu-west".to_owned(),
        };
        let t2 = BlobDeduplicationTier::MultiTenantPartitionedAead {
            tenant_id: 2,
            jurisdiction: "eu-west".to_owned(),
        };
        assert_ne!(t1.dedup_partition_key(&cid), t2.dedup_partition_key(&cid));

        let mut scoped_blob = make_blob(30, b"data", "text/plain");
        scoped_blob.residency_scope = BlobResidencyScope::Scoped {
            jurisdictions: BTreeSet::from(["eu-west".to_owned()]),
        };
        assert!(matches!(
            BlobDeduplicationTier::PublicImmutablePlaintext.validate_for_blob(&scoped_blob),
            Err(BlobObjectError::DeduplicationPolicyViolation(_))
        ));
    }

    #[test]
    fn thumbnail_enforces_monotonic_key_epoch_and_group_epoch() {
        let key = test_key(77);
        let graph = LogicalGraphId::new([7u8; 32]);
        let mut g = BlobLineageGraph::new();

        // Source at KeyedTenantAead { key_epoch: 5 }
        let mut src_aead = make_blob(40, b"source image payload bytes", "image/png");
        src_aead.encryption = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 5 };
        let src_aead_opened = src_aead.sign(graph, "ctx", "a", &key).unwrap();
        g.register(&src_aead_opened).unwrap();

        // Older key_epoch (4 < 5) rejected
        let mut old_aead = make_blob(41, b"thumb4", "image/webp");
        old_aead.encryption = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 4 };
        let old_aead_opened = old_aead.sign(graph, "ctx", "a", &key).unwrap();
        g.register(&old_aead_opened).unwrap();
        assert!(matches!(
            g.add_edge(BlobLineageEdge {
                from: old_aead_opened.id,
                to: src_aead_opened.id,
                kind: BlobLineageKind::ThumbnailOf {
                    max_decode_bytes: 1024,
                },
            }),
            Err(BlobObjectError::ThumbnailAuthorityRelaxation(_))
        ));

        // Same key_epoch (5), newer key_epoch (6), and stronger GroupE2ee (0) accepted
        for (idx, enc) in [
            (
                42u8,
                BlobEncryptionProfile::KeyedTenantAead { key_epoch: 5 },
            ),
            (
                43u8,
                BlobEncryptionProfile::KeyedTenantAead { key_epoch: 6 },
            ),
            (44u8, BlobEncryptionProfile::GroupE2ee { group_epoch: 0 }),
        ] {
            let mut prev = make_blob(idx, b"thumb", "image/webp");
            prev.encryption = enc;
            let opened = prev.sign(graph, "ctx", "a", &key).unwrap();
            g.register(&opened).unwrap();
            g.add_edge(BlobLineageEdge {
                from: opened.id,
                to: src_aead_opened.id,
                kind: BlobLineageKind::ThumbnailOf {
                    max_decode_bytes: 1024,
                },
            })
            .unwrap();
        }
        assert_eq!(g.thumbnails_of(&src_aead_opened.id).len(), 3);

        // Source at GroupE2ee { group_epoch: 3 }
        let mut src_e2ee = make_blob(50, b"source e2ee image payload", "image/png");
        src_e2ee.encryption = BlobEncryptionProfile::GroupE2ee { group_epoch: 3 };
        let src_e2ee_opened = src_e2ee.sign(graph, "ctx", "a", &key).unwrap();
        g.register(&src_e2ee_opened).unwrap();

        // Older group_epoch (2 < 3) and weaker KeyedTenantAead { key_epoch: 99 } rejected
        for (idx, enc) in [
            (51u8, BlobEncryptionProfile::GroupE2ee { group_epoch: 2 }),
            (
                52u8,
                BlobEncryptionProfile::KeyedTenantAead { key_epoch: 99 },
            ),
        ] {
            let mut bad = make_blob(idx, b"bad-t", "image/webp");
            bad.encryption = enc;
            let opened = bad.sign(graph, "ctx", "a", &key).unwrap();
            g.register(&opened).unwrap();
            assert!(matches!(
                g.add_edge(BlobLineageEdge {
                    from: opened.id,
                    to: src_e2ee_opened.id,
                    kind: BlobLineageKind::ThumbnailOf {
                        max_decode_bytes: 1024,
                    },
                }),
                Err(BlobObjectError::ThumbnailAuthorityRelaxation(_))
            ));
        }

        // Same group_epoch (3) and newer group_epoch (4) accepted
        for (idx, enc) in [
            (53u8, BlobEncryptionProfile::GroupE2ee { group_epoch: 3 }),
            (54u8, BlobEncryptionProfile::GroupE2ee { group_epoch: 4 }),
        ] {
            let mut ok = make_blob(idx, b"ok-t", "image/webp");
            ok.encryption = enc;
            let opened = ok.sign(graph, "ctx", "a", &key).unwrap();
            g.register(&opened).unwrap();
            g.add_edge(BlobLineageEdge {
                from: opened.id,
                to: src_e2ee_opened.id,
                kind: BlobLineageKind::ThumbnailOf {
                    max_decode_bytes: 1024,
                },
            })
            .unwrap();
        }
        assert_eq!(g.thumbnails_of(&src_e2ee_opened.id).len(), 2);
    }
}
