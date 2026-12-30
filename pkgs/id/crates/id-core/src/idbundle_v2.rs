//! Streaming `IDBUNDLE/2` reader/extractor, whole-node backup manifest, and
//! optional `BagIt` v1.0 companion emitter/verifier (`#22035`, `IDEA-0647`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::idbundle::{IdBundleError, IdBundleV2VerifiedEntry, verify_idbundle_v2};

/// Archive entry name reserved for the whole-node backup manifest JSON.
pub const NODE_BACKUP_MANIFEST_ENTRY: &str = "manifest.json";
/// Schema identifier carried by [`NodeBackupManifest`].
pub const NODE_BACKUP_SCHEMA_V2: &str = "id.backup/v2";
/// Media type for binary streaming `IDBUNDLE/2` archives.
pub const IDBUNDLE_V2_MEDIA_TYPE: &str = "application/vnd.id.bundle.v2";
/// Fixed streaming copy buffer size (64 KiB).
pub const IDBUNDLE_V2_CHUNK_BYTES: usize = 64 * 1024;
/// Maximum permitted metadata entry size when reading JSON manifests into RAM (16 MiB).
pub const MAX_MANIFEST_ENTRY_BYTES: u64 = 16 * 1024 * 1024;
/// Default hard archive size ceiling (16 GiB).
pub const DEFAULT_MAX_ARCHIVE_BYTES: u64 = 16 * 1024 * 1024 * 1024;
/// `BagIt` v1.0 declaration file name.
pub const BAGIT_TXT_NAME: &str = "bagit.txt";
/// `BagIt` BLAKE3 payload manifest file name.
pub const BAGIT_MANIFEST_BLAKE3_NAME: &str = "manifest-blake3.txt";
/// `BagIt` BLAKE3 tag manifest file name.
pub const BAGIT_TAGMANIFEST_BLAKE3_NAME: &str = "tagmanifest-blake3.txt";

const NODE_BACKUP_MANIFEST_DIGEST_DOMAIN: &[u8] = b"developing-today/id/node-backup-manifest/v2\0";
const BAGIT_DECLARATION: &str = "BagIt-Version: 1.0\nTag-File-Character-Encoding: UTF-8\n";
const MAX_MEDIA_TYPE_BYTES: usize = 1024;

fn io_err(err: impl std::fmt::Display) -> IdBundleError {
    IdBundleError::IoError(err.to_string())
}

fn decode_err(msg: impl Into<String>) -> IdBundleError {
    IdBundleError::DecodeError(msg.into())
}

/// Validate a logical archive/manifest entry path fail-closed.
#[must_use]
pub fn is_safe_bundle_v2_path(name: &str) -> bool {
    if name.is_empty()
        || name.starts_with('/')
        || name.ends_with('/')
        || name.contains('\\')
        || name.bytes().any(|b| b < 0x20 || b == 0x7f)
    {
        return false;
    }
    let bytes = name.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return false;
    }
    name.split('/')
        .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

/// Returns `true` iff `s` is a valid 64-character lowercase hexadecimal digest.
#[must_use]
pub fn is_lowercase_hex_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn read_exact_v2<R: Read>(source: &mut R, buf: &mut [u8], what: &str) -> Result<(), IdBundleError> {
    source.read_exact(buf).map_err(|err| {
        if err.kind() == std::io::ErrorKind::UnexpectedEof {
            decode_err(format!("truncated IDBUNDLE/2 {what}"))
        } else {
            io_err(err)
        }
    })
}

fn read_and_verify_entry_header<R: Read + Seek>(
    source: &mut R,
    entry: &IdBundleV2VerifiedEntry,
) -> Result<String, IdBundleError> {
    source.seek(SeekFrom::Start(entry.offset)).map_err(io_err)?;
    let mut marker = [0_u8; 1];
    read_exact_v2(source, &mut marker, "entry marker")?;
    if marker[0] != 1 {
        return Err(decode_err(format!("bad marker {}", marker[0])));
    }
    let mut lens = [0_u8; 16];
    read_exact_v2(source, &mut lens, "entry header lengths")?;
    let name_len = u32::from_le_bytes([lens[0], lens[1], lens[2], lens[3]]) as usize;
    let media_type_len = u32::from_le_bytes([lens[4], lens[5], lens[6], lens[7]]) as usize;
    let framed_length = u64::from_le_bytes([
        lens[8], lens[9], lens[10], lens[11], lens[12], lens[13], lens[14], lens[15],
    ]);
    if framed_length != entry.length {
        return Err(IdBundleError::EntryLengthMismatch {
            name: entry.name.clone(),
            expected: entry.length,
            actual: framed_length,
        });
    }
    if name_len != entry.name.len() {
        return Err(decode_err("framed name length mismatch"));
    }
    let mut framed_name = vec![0_u8; name_len];
    read_exact_v2(source, &mut framed_name, "entry name")?;
    if framed_name != entry.name.as_bytes() {
        return Err(decode_err("framed name mismatch"));
    }
    if media_type_len > MAX_MEDIA_TYPE_BYTES {
        return Err(decode_err("framed media_type exceeds limit"));
    }
    let mut media_buf = vec![0_u8; media_type_len];
    read_exact_v2(source, &mut media_buf, "entry media_type")?;
    let media_type =
        String::from_utf8(media_buf).map_err(|_err| decode_err("invalid UTF-8 media_type"))?;
    if media_type.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(decode_err("media_type contains control bytes"));
    }
    Ok(media_type)
}

/// Verified streaming reader and entry extractor for `IDBUNDLE/2` archives.
#[derive(Debug)]
pub struct IdBundleV2Reader<R> {
    source: R,
    entries: Vec<IdBundleV2VerifiedEntry>,
    media_types: Vec<String>,
    by_name: BTreeMap<String, usize>,
}

impl<R: Read + Seek> IdBundleV2Reader<R> {
    /// Open and fully stream-verify an `IDBUNDLE/2` archive before exposing entries.
    pub fn open_verified(mut source: R) -> Result<Self, IdBundleError> {
        let entries = verify_idbundle_v2(&mut source)?;
        let mut by_name = BTreeMap::new();
        let mut media_types = Vec::with_capacity(entries.len());
        for (idx, entry) in entries.iter().enumerate() {
            if !is_safe_bundle_v2_path(&entry.name) {
                return Err(IdBundleError::UnsafeEntryName(entry.name.clone()));
            }
            if by_name.insert(entry.name.clone(), idx).is_some() {
                return Err(IdBundleError::DuplicateEntry(entry.name.clone()));
            }
            media_types.push(read_and_verify_entry_header(&mut source, entry)?);
        }
        Ok(Self {
            source,
            entries,
            media_types,
            by_name,
        })
    }

    /// All verified entries in archive order.
    #[must_use]
    pub fn entries(&self) -> &[IdBundleV2VerifiedEntry] {
        &self.entries
    }

    /// All verified framed `media_type` strings parallel to [`Self::entries`].
    #[must_use]
    pub fn media_types(&self) -> &[String] {
        &self.media_types
    }

    /// Look up one verified entry by exact relative path.
    #[must_use]
    pub fn entry(&self, name: &str) -> Option<&IdBundleV2VerifiedEntry> {
        self.by_name.get(name).and_then(|&i| self.entries.get(i))
    }

    /// Look up one verified entry's framed `media_type` by exact relative path.
    #[must_use]
    pub fn entry_media_type(&self, name: &str) -> Option<&str> {
        self.by_name
            .get(name)
            .and_then(|&i| self.media_types.get(i))
            .map(String::as_str)
    }

    /// Sum of all verified entry payload lengths (saturating on overflow).
    #[must_use]
    pub fn total_payload_bytes(&self) -> u64 {
        self.entries
            .iter()
            .fold(0_u64, |acc, e| acc.saturating_add(e.length))
    }

    /// Stream the payload of `name` directly into `sink` in 64 KiB chunks while
    /// re-verifying framed header + `media_type` and recomputing BLAKE3-256.
    pub fn extract_entry_to<W: Write>(
        &mut self,
        name: &str,
        sink: &mut W,
    ) -> Result<IdBundleV2VerifiedEntry, IdBundleError> {
        if !is_safe_bundle_v2_path(name) {
            return Err(IdBundleError::UnsafeEntryName(name.to_owned()));
        }
        let idx = *self
            .by_name
            .get(name)
            .ok_or_else(|| decode_err(format!("IDBUNDLE/2 entry not found: {name}")))?;
        let entry = self.entries[idx].clone();
        let expected_media_type = &self.media_types[idx];
        let framed_media_type = read_and_verify_entry_header(&mut self.source, &entry)?;
        if framed_media_type != *expected_media_type {
            return Err(decode_err(format!(
                "IDBUNDLE/2 entry {:?} framed media_type changed from {:?} to {:?}",
                entry.name, expected_media_type, framed_media_type
            )));
        }

        let mut remaining = entry.length;
        let mut hasher = blake3::Hasher::new();
        let mut buf = vec![0_u8; IDBUNDLE_V2_CHUNK_BYTES];
        while remaining > 0 {
            let chunk_len = usize::try_from(remaining.min(buf.len() as u64))
                .map_err(|_err| decode_err("chunk length overflow"))?;
            let read_n = self.source.read(&mut buf[..chunk_len]).map_err(io_err)?;
            if read_n == 0 {
                return Err(IdBundleError::EntryLengthMismatch {
                    name: entry.name.clone(),
                    expected: entry.length,
                    actual: entry.length - remaining,
                });
            }
            hasher.update(&buf[..read_n]);
            sink.write_all(&buf[..read_n]).map_err(io_err)?;
            remaining -= read_n as u64;
        }
        let actual_hex = hasher.finalize().to_hex().to_string();
        if actual_hex != entry.blake3 {
            return Err(IdBundleError::EntryDigestMismatch {
                name: entry.name.clone(),
                expected: entry.blake3,
                actual: actual_hex,
            });
        }
        Ok(entry)
    }

    /// Read a bounded metadata entry (such as `manifest.json`) into memory.
    pub fn read_entry_bounded(
        &mut self,
        name: &str,
        max_bytes: u64,
    ) -> Result<Vec<u8>, IdBundleError> {
        let entry_len = self
            .entry(name)
            .ok_or_else(|| decode_err(format!("IDBUNDLE/2 entry not found: {name}")))?
            .length;
        if entry_len > max_bytes {
            return Err(decode_err(format!(
                "IDBUNDLE/2 entry {name:?} length {entry_len} exceeds limit {max_bytes}"
            )));
        }
        let cap = usize::try_from(entry_len).map_err(|_err| decode_err("entry size overflow"))?;
        let mut out = Vec::with_capacity(cap);
        let _ = self.extract_entry_to(name, &mut out)?;
        Ok(out)
    }

    /// Consume the reader and return the underlying stream.
    #[must_use]
    pub fn into_inner(self) -> R {
        self.source
    }
}

/// Classification of one file entry recorded inside [`NodeBackupManifest`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupEntryKind {
    /// Embedded `redb` database file (e.g. `.default-home.redb`, `.game-persistence.redb`).
    RedbStore,
    /// World directory artifact (`journal.jsonl`, `directory.jsonl`, `modules/*`).
    WorldFile,
    /// Node metadata or configuration file.
    NodeMetadata,
    /// Instance checkpoint/replay archive artifact.
    InstanceArtifact,
    /// Other node-local file preserved in backup.
    Other,
}

impl BackupEntryKind {
    /// Canonical lowercase wire tag used in digest calculations.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RedbStore => "redb_store",
            Self::WorldFile => "world_file",
            Self::NodeMetadata => "node_metadata",
            Self::InstanceArtifact => "instance_artifact",
            Self::Other => "other",
        }
    }
}

/// One file inventory row inside [`NodeBackupManifest`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeBackupManifestEntry {
    /// Confined relative archive path.
    pub name: String,
    /// Media type recorded for this entry.
    pub media_type: String,
    /// Exact payload length in bytes.
    pub length: u64,
    /// Lowercase 64-hex-char BLAKE3-256 digest of the payload bytes.
    pub blake3: String,
    /// Logical backup category.
    pub kind: BackupEntryKind,
}

/// Whole-node `IDBUNDLE/2` backup manifest (`schema = "id.backup/v2"`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeBackupManifest {
    /// Schema identifier (`"id.backup/v2"`).
    pub schema: String,
    /// Node identifier that produced the backup.
    pub node_id: String,
    /// Deterministic or operator-supplied backup identifier.
    pub backup_id: String,
    /// Caller-supplied timestamp in milliseconds when the backup was created.
    pub created_at_ms: u64,
    /// Logical `redb` store paths included in the backup (sorted).
    pub stores: Vec<String>,
    /// Logical world identifiers included in the backup (sorted).
    pub worlds: Vec<String>,
    /// Logical game/utility instance identifiers present in the backup (sorted).
    pub instances: Vec<String>,
    /// Complete sorted inventory of payload entries (excluding `manifest.json` itself).
    pub entries: Vec<NodeBackupManifestEntry>,
    /// Lowercase 64-hex-char domain-separated BLAKE3-256 digest over all fields above.
    pub manifest_digest: String,
}

impl NodeBackupManifest {
    /// Construct a canonical [`NodeBackupManifest`] and compute its
    /// deterministic [`Self::manifest_digest`].
    pub fn build(
        node_id: impl Into<String>,
        backup_id: impl Into<String>,
        created_at_ms: u64,
        mut stores: Vec<String>,
        mut worlds: Vec<String>,
        mut instances: Vec<String>,
        mut entries: Vec<NodeBackupManifestEntry>,
    ) -> Result<Self, IdBundleError> {
        for list in [&mut stores, &mut worlds, &mut instances] {
            list.sort();
            list.dedup();
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));

        let mut manifest = Self {
            schema: NODE_BACKUP_SCHEMA_V2.to_owned(),
            node_id: node_id.into(),
            backup_id: backup_id.into(),
            created_at_ms,
            stores,
            worlds,
            instances,
            entries,
            manifest_digest: String::new(),
        };
        manifest.validate_fields()?;
        manifest.manifest_digest = manifest.compute_digest()?;
        Ok(manifest)
    }

    fn validate_fields(&self) -> Result<(), IdBundleError> {
        if self.schema != NODE_BACKUP_SCHEMA_V2 {
            return Err(IdBundleError::InvalidHeader(format!(
                "unsupported backup manifest schema {:?} (expected {NODE_BACKUP_SCHEMA_V2:?})",
                self.schema
            )));
        }
        for (field, val) in [("node_id", &self.node_id), ("backup_id", &self.backup_id)] {
            if val.trim().is_empty() || val.bytes().any(|b| b < 0x20 || b == 0x7f) {
                return Err(decode_err(format!(
                    "backup manifest {field} must be non-empty and control-free"
                )));
            }
        }
        let mut seen = BTreeSet::new();
        for entry in &self.entries {
            if !is_safe_bundle_v2_path(&entry.name) {
                return Err(IdBundleError::UnsafeEntryName(entry.name.clone()));
            }
            if entry.name == NODE_BACKUP_MANIFEST_ENTRY || !seen.insert(entry.name.as_str()) {
                return Err(IdBundleError::DuplicateEntry(entry.name.clone()));
            }
            if !is_lowercase_hex_digest(&entry.blake3) {
                return Err(decode_err(format!(
                    "invalid BLAKE3 hex digest in manifest for {:?}",
                    entry.name
                )));
            }
        }
        Ok(())
    }

    /// Recompute the domain-separated BLAKE3-256 digest over canonical manifest fields.
    pub fn compute_digest(&self) -> Result<String, IdBundleError> {
        self.validate_fields()?;
        let mut hasher = blake3::Hasher::new();
        hasher.update(NODE_BACKUP_MANIFEST_DIGEST_DOMAIN);
        hash_len_prefixed(&mut hasher, self.schema.as_bytes());
        hash_len_prefixed(&mut hasher, self.node_id.as_bytes());
        hash_len_prefixed(&mut hasher, self.backup_id.as_bytes());
        hasher.update(&self.created_at_ms.to_le_bytes());
        hash_str_slice(&mut hasher, &self.stores);
        hash_str_slice(&mut hasher, &self.worlds);
        hash_str_slice(&mut hasher, &self.instances);
        hasher.update(&(self.entries.len() as u64).to_le_bytes());
        for entry in &self.entries {
            hash_len_prefixed(&mut hasher, entry.name.as_bytes());
            hash_len_prefixed(&mut hasher, entry.media_type.as_bytes());
            hasher.update(&entry.length.to_le_bytes());
            hash_len_prefixed(&mut hasher, entry.blake3.as_bytes());
            hash_len_prefixed(&mut hasher, entry.kind.as_str().as_bytes());
        }
        Ok(hasher.finalize().to_hex().to_string())
    }

    /// Verify schema, field hygiene, and exact [`Self::manifest_digest`] match.
    pub fn verify(&self) -> Result<(), IdBundleError> {
        self.validate_fields()?;
        let actual = self.compute_digest()?;
        if actual != self.manifest_digest {
            return Err(IdBundleError::ManifestDigestMismatch {
                expected: self.manifest_digest.clone(),
                actual,
            });
        }
        Ok(())
    }

    /// Verify this manifest AND cross-check 1:1 parity against verified archive entries.
    pub fn verify_against_archive_entries(
        &self,
        archive_entries: &[IdBundleV2VerifiedEntry],
    ) -> Result<(), IdBundleError> {
        self.verify()?;
        let mut archive_map: BTreeMap<&str, &IdBundleV2VerifiedEntry> = BTreeMap::new();
        let mut saw_manifest = false;
        for entry in archive_entries {
            if entry.name == NODE_BACKUP_MANIFEST_ENTRY {
                saw_manifest = true;
                continue;
            }
            if archive_map.insert(entry.name.as_str(), entry).is_some() {
                return Err(IdBundleError::DuplicateEntry(entry.name.clone()));
            }
        }
        if !saw_manifest {
            return Err(decode_err(format!(
                "archive is missing required {NODE_BACKUP_MANIFEST_ENTRY:?} entry"
            )));
        }
        for declared in &self.entries {
            let Some(actual) = archive_map.remove(declared.name.as_str()) else {
                return Err(decode_err(format!(
                    "manifest entry {:?} is missing from IDBUNDLE/2 archive",
                    declared.name
                )));
            };
            if actual.length != declared.length {
                return Err(IdBundleError::EntryLengthMismatch {
                    name: declared.name.clone(),
                    expected: declared.length,
                    actual: actual.length,
                });
            }
            if actual.blake3 != declared.blake3 {
                return Err(IdBundleError::EntryDigestMismatch {
                    name: declared.name.clone(),
                    expected: declared.blake3.clone(),
                    actual: actual.blake3.clone(),
                });
            }
        }
        if let Some((extra_name, _)) = archive_map.into_iter().next() {
            return Err(decode_err(format!(
                "IDBUNDLE/2 archive contains undeclared extra entry {extra_name:?}"
            )));
        }
        Ok(())
    }

    /// Verify this manifest AND cross-check 1:1 parity (including framed `media_type`)
    /// against an open [`IdBundleV2Reader`].
    pub fn verify_against_reader<R: Read + Seek>(
        &self,
        reader: &IdBundleV2Reader<R>,
    ) -> Result<(), IdBundleError> {
        self.verify_against_archive_entries(reader.entries())?;
        if reader.entry_media_type(NODE_BACKUP_MANIFEST_ENTRY) != Some("application/json") {
            return Err(decode_err(format!(
                "archive {NODE_BACKUP_MANIFEST_ENTRY:?} framed media_type mismatch"
            )));
        }
        for declared in &self.entries {
            let actual_mt = reader.entry_media_type(&declared.name).ok_or_else(|| {
                decode_err(format!(
                    "manifest entry {:?} missing framed media_type",
                    declared.name
                ))
            })?;
            if actual_mt != declared.media_type {
                return Err(decode_err(format!(
                    "entry {:?} framed media_type {actual_mt:?} != manifest {:?}",
                    declared.name, declared.media_type
                )));
            }
        }
        Ok(())
    }

    /// Decode the 32-byte binary digest of [`Self::manifest_digest`].
    pub fn manifest_digest_bytes(&self) -> Result<[u8; 32], IdBundleError> {
        decode_hex_32(&self.manifest_digest)
    }
}

fn hash_len_prefixed(hasher: &mut blake3::Hasher, bytes: &[u8]) {
    hasher.update(&(bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

fn hash_str_slice(hasher: &mut blake3::Hasher, items: &[String]) {
    hasher.update(&(items.len() as u64).to_le_bytes());
    for item in items {
        hash_len_prefixed(hasher, item.as_bytes());
    }
}

fn decode_hex_32(hex_str: &str) -> Result<[u8; 32], IdBundleError> {
    if !is_lowercase_hex_digest(hex_str) {
        return Err(decode_err(format!(
            "expected 64 lowercase hex chars, got {hex_str:?}"
        )));
    }
    let bytes = hex_str.as_bytes();
    let mut out = [0_u8; 32];
    for (idx, slot) in out.iter_mut().enumerate() {
        let nibble = |b: u8| match b {
            b'0'..=b'9' => Ok(b - b'0'),
            b'a'..=b'f' => Ok(b - b'a' + 10),
            _ => Err(decode_err("invalid hex nibble")),
        };
        *slot = (nibble(bytes[idx * 2])? << 4) | nibble(bytes[idx * 2 + 1])?;
    }
    Ok(out)
}

/// Errors returned while emitting or verifying a `BagIt` v1.0 companion directory.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BagItError {
    /// Underlying filesystem I/O failure.
    #[error("BagIt I/O error: {0}")]
    Io(String),
    /// A path in the manifest or directory is unsafe, traverses outside `bag_root`,
    /// or is a symlink.
    #[error("unsafe BagIt path: {0}")]
    UnsafePath(String),
    /// `bagit.txt` header is missing or malformed.
    #[error("invalid bagit.txt declaration: {0}")]
    InvalidDeclaration(String),
    /// A manifest or tag-manifest line failed to parse or contained duplicates.
    #[error("malformed BagIt manifest {file}: {detail}")]
    MalformedManifest {
        /// Manifest file name.
        file: String,
        /// Parse failure detail.
        detail: String,
    },
    /// A file listed in the manifest is missing from disk.
    #[error("missing BagIt payload or tag file: {0}")]
    MissingFile(String),
    /// An unlisted extra file exists under `data/`.
    #[error("unlisted extra file in BagIt payload directory: {0}")]
    ExtraPayloadFile(String),
    /// A file's streamed BLAKE3-256 digest does not match its manifest entry.
    #[error("BagIt digest mismatch for {path:?}: expected {expected}, actual {actual}")]
    DigestMismatch {
        /// Relative path inside the bag.
        path: String,
        /// Expected hex digest.
        expected: String,
        /// Actual computed hex digest.
        actual: String,
    },
}

/// Summary returned by [`write_bagit_companion`] and [`verify_bagit_companion`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BagItReport {
    /// Number of payload files covered by `manifest-blake3.txt`.
    pub payload_file_count: usize,
    /// Total payload bytes hashed across all payload files.
    pub total_payload_bytes: u64,
    /// Lowercase 64-hex-char BLAKE3-256 digest of `manifest-blake3.txt`.
    pub manifest_blake3: String,
    /// Lowercase 64-hex-char BLAKE3-256 digest of `tagmanifest-blake3.txt`.
    pub tagmanifest_blake3: String,
    /// Verified payload entries mapping relative `data/...` path to BLAKE3-256 hex digest.
    #[serde(default)]
    pub verified_payload_digests: BTreeMap<String, String>,
}

fn bag_io(err: impl std::fmt::Display) -> BagItError {
    BagItError::Io(err.to_string())
}

fn verify_bag_root(bag_root: &Path) -> Result<(), BagItError> {
    let root_meta = fs::symlink_metadata(bag_root).map_err(bag_io)?;
    if root_meta.file_type().is_symlink() || !root_meta.file_type().is_dir() {
        return Err(BagItError::UnsafePath(bag_root.display().to_string()));
    }
    Ok(())
}

fn stream_blake3_file(path: &Path) -> Result<(String, u64), BagItError> {
    let meta = fs::symlink_metadata(path).map_err(bag_io)?;
    if meta.file_type().is_symlink() {
        return Err(BagItError::UnsafePath(format!(
            "symlink rejected: {}",
            path.display()
        )));
    }
    if !meta.is_file() {
        return Err(BagItError::UnsafePath(format!(
            "expected regular file: {}",
            path.display()
        )));
    }
    let mut file = File::open(path).map_err(bag_io)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0_u8; IDBUNDLE_V2_CHUNK_BYTES];
    let mut total = 0_u64;
    loop {
        let n = file.read(&mut buf).map_err(bag_io)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    Ok((hasher.finalize().to_hex().to_string(), total))
}

fn ensure_no_symlink_components(root: &Path, rel: &str) -> Result<PathBuf, BagItError> {
    if !is_safe_bundle_v2_path(rel) {
        return Err(BagItError::UnsafePath(rel.to_owned()));
    }
    let mut current = root.to_path_buf();
    for seg in rel.split('/') {
        current.push(seg);
        if let Ok(meta) = fs::symlink_metadata(&current)
            && meta.file_type().is_symlink()
        {
            return Err(BagItError::UnsafePath(format!(
                "symlink component rejected: {rel}"
            )));
        }
    }
    Ok(current)
}

fn collect_data_files(
    dir: &Path,
    prefix: &str,
    out: &mut BTreeSet<String>,
) -> Result<(), BagItError> {
    let dir_meta = fs::symlink_metadata(dir).map_err(bag_io)?;
    if dir_meta.file_type().is_symlink() {
        return Err(BagItError::UnsafePath(format!(
            "symlink directory rejected: {}",
            dir.display()
        )));
    }
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(bag_io)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(bag_io)?;
    entries.sort_by_key(fs::DirEntry::file_name);

    for entry in entries {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(bag_io)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if !is_safe_bundle_v2_path(&rel) {
            return Err(BagItError::UnsafePath(rel));
        }
        if meta.file_type().is_symlink() {
            return Err(BagItError::UnsafePath(format!("symlink rejected: {rel}")));
        }
        if meta.file_type().is_dir() {
            collect_data_files(&path, &rel, out)?;
        } else if meta.is_file() {
            out.insert(rel);
        } else {
            return Err(BagItError::UnsafePath(format!(
                "unsupported file type: {rel}"
            )));
        }
    }
    Ok(())
}

fn parse_bagit_manifest(
    file_name: &str,
    text: &str,
) -> Result<BTreeMap<String, String>, BagItError> {
    let mut map = BTreeMap::new();
    for (idx, raw_line) in text.lines().enumerate() {
        if raw_line.is_empty() {
            continue;
        }
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let mut parts = line.splitn(2, [' ', '\t']);
        let digest = parts.next().unwrap_or("");
        let rest = parts
            .next()
            .map_or("", |s| s.trim_start_matches([' ', '\t']));
        if !is_lowercase_hex_digest(digest) || rest.is_empty() {
            return Err(BagItError::MalformedManifest {
                file: file_name.to_owned(),
                detail: format!("invalid digest/path entry at line {}", idx + 1),
            });
        }
        if !is_safe_bundle_v2_path(rest) {
            return Err(BagItError::UnsafePath(rest.to_owned()));
        }
        if map.insert(rest.to_owned(), digest.to_owned()).is_some() {
            return Err(BagItError::MalformedManifest {
                file: file_name.to_owned(),
                detail: format!("duplicate entry {rest:?}"),
            });
        }
    }
    Ok(map)
}

/// Emit standard `BagIt` v1.0 companion files (`bagit.txt`, `manifest-blake3.txt`,
/// and `tagmanifest-blake3.txt`) for all payload files under `<bag_root>/data/`.
pub fn write_bagit_companion(bag_root: &Path) -> Result<BagItReport, BagItError> {
    verify_bag_root(bag_root)?;
    let data_dir = ensure_no_symlink_components(bag_root, "data")?;
    if !data_dir.is_dir() {
        return Err(BagItError::MissingFile("data".into()));
    }
    let mut rel_files = BTreeSet::new();
    collect_data_files(&data_dir, "data", &mut rel_files)?;

    let mut manifest_body = String::new();
    let mut total_payload_bytes = 0_u64;
    let mut verified_payload_digests = BTreeMap::new();
    for rel in &rel_files {
        let full = ensure_no_symlink_components(bag_root, rel)?;
        let (digest, len) = stream_blake3_file(&full)?;
        total_payload_bytes = total_payload_bytes.saturating_add(len);
        let _ = writeln!(manifest_body, "{digest}  {rel}");
        verified_payload_digests.insert(rel.clone(), digest);
    }

    let bagit_path = ensure_no_symlink_components(bag_root, BAGIT_TXT_NAME)?;
    fs::write(&bagit_path, BAGIT_DECLARATION).map_err(bag_io)?;
    let manifest_path = ensure_no_symlink_components(bag_root, BAGIT_MANIFEST_BLAKE3_NAME)?;
    fs::write(&manifest_path, manifest_body.as_bytes()).map_err(bag_io)?;

    let (bagit_digest, _) = stream_blake3_file(&bagit_path)?;
    let (manifest_digest, _) = stream_blake3_file(&manifest_path)?;
    let tagmanifest_body = format!(
        "{bagit_digest}  {BAGIT_TXT_NAME}\n{manifest_digest}  {BAGIT_MANIFEST_BLAKE3_NAME}\n"
    );
    let tagmanifest_path = ensure_no_symlink_components(bag_root, BAGIT_TAGMANIFEST_BLAKE3_NAME)?;
    fs::write(&tagmanifest_path, tagmanifest_body.as_bytes()).map_err(bag_io)?;
    let (tagmanifest_digest, _) = stream_blake3_file(&tagmanifest_path)?;

    Ok(BagItReport {
        payload_file_count: rel_files.len(),
        total_payload_bytes,
        manifest_blake3: manifest_digest,
        tagmanifest_blake3: tagmanifest_digest,
        verified_payload_digests,
    })
}

fn verify_bag_file_digest(
    bag_root: &Path,
    rel: &str,
    expected_digest: &str,
) -> Result<u64, BagItError> {
    let full = ensure_no_symlink_components(bag_root, rel)?;
    if !full.exists() {
        return Err(BagItError::MissingFile(rel.to_owned()));
    }
    let (actual, len) = stream_blake3_file(&full)?;
    if actual != expected_digest {
        return Err(BagItError::DigestMismatch {
            path: rel.to_owned(),
            expected: expected_digest.to_owned(),
            actual,
        });
    }
    Ok(len)
}

/// Stream-verify a `BagIt` v1.0 companion directory fail-closed.
pub fn verify_bagit_companion(bag_root: &Path) -> Result<BagItReport, BagItError> {
    verify_bag_root(bag_root)?;
    let bagit_path = ensure_no_symlink_components(bag_root, BAGIT_TXT_NAME)?;
    let manifest_path = ensure_no_symlink_components(bag_root, BAGIT_MANIFEST_BLAKE3_NAME)?;
    let tagmanifest_path = ensure_no_symlink_components(bag_root, BAGIT_TAGMANIFEST_BLAKE3_NAME)?;
    for (path, name) in [
        (&bagit_path, BAGIT_TXT_NAME),
        (&manifest_path, BAGIT_MANIFEST_BLAKE3_NAME),
        (&tagmanifest_path, BAGIT_TAGMANIFEST_BLAKE3_NAME),
    ] {
        if !path.is_file() {
            return Err(BagItError::MissingFile(name.into()));
        }
    }
    if fs::read_to_string(&bagit_path).map_err(bag_io)? != BAGIT_DECLARATION {
        return Err(BagItError::InvalidDeclaration(
            "bagit.txt does not match BagIt 1.0 UTF-8 declaration".into(),
        ));
    }

    let tagmanifest_text = fs::read_to_string(&tagmanifest_path).map_err(bag_io)?;
    let tag_entries = parse_bagit_manifest(BAGIT_TAGMANIFEST_BLAKE3_NAME, &tagmanifest_text)?;
    for required_tag in [BAGIT_TXT_NAME, BAGIT_MANIFEST_BLAKE3_NAME] {
        if !tag_entries.contains_key(required_tag) {
            return Err(BagItError::MalformedManifest {
                file: BAGIT_TAGMANIFEST_BLAKE3_NAME.into(),
                detail: format!("missing required tag entry {required_tag:?}"),
            });
        }
    }
    for (rel, expected_digest) in &tag_entries {
        let _ = verify_bag_file_digest(bag_root, rel, expected_digest)?;
    }

    let manifest_text = fs::read_to_string(&manifest_path).map_err(bag_io)?;
    let manifest_entries = parse_bagit_manifest(BAGIT_MANIFEST_BLAKE3_NAME, &manifest_text)?;
    let data_dir = ensure_no_symlink_components(bag_root, "data")?;
    if !data_dir.is_dir() {
        return Err(BagItError::MissingFile("data".into()));
    }
    let mut actual_files = BTreeSet::new();
    collect_data_files(&data_dir, "data", &mut actual_files)?;

    let mut total_payload_bytes = 0_u64;
    for (rel, expected_digest) in &manifest_entries {
        if !rel.starts_with("data/")
            || Path::new(rel)
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(BagItError::UnsafePath(rel.clone()));
        }
        if !actual_files.remove(rel) {
            return Err(BagItError::MissingFile(rel.clone()));
        }
        let len = verify_bag_file_digest(bag_root, rel, expected_digest)?;
        total_payload_bytes = total_payload_bytes.saturating_add(len);
    }
    if let Some(extra) = actual_files.into_iter().next() {
        return Err(BagItError::ExtraPayloadFile(extra));
    }

    let (manifest_blake3, _) = stream_blake3_file(&manifest_path)?;
    let (tagmanifest_blake3, _) = stream_blake3_file(&tagmanifest_path)?;
    Ok(BagItReport {
        payload_file_count: manifest_entries.len(),
        total_payload_bytes,
        manifest_blake3,
        tagmanifest_blake3,
        verified_payload_digests: manifest_entries,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::io::Cursor;

    use crate::idbundle::IdBundleV2Writer;

    use super::*;

    fn build_sample_archive(big_len: usize) -> (Vec<u8>, Vec<u8>, NodeBackupManifest) {
        let big_payload: Vec<u8> = (0..big_len)
            .map(|i| u8::try_from((i * 31 + 7) % 251).unwrap())
            .collect();
        let small_payload = b"world journal line 1\n".to_vec();

        let entries = vec![
            NodeBackupManifestEntry {
                name: "stores/game-persistence.redb".into(),
                media_type: "application/octet-stream".into(),
                length: big_payload.len() as u64,
                blake3: blake3::hash(&big_payload).to_hex().to_string(),
                kind: BackupEntryKind::RedbStore,
            },
            NodeBackupManifestEntry {
                name: "worlds/chess-1/journal.jsonl".into(),
                media_type: "application/x-ndjson".into(),
                length: small_payload.len() as u64,
                blake3: blake3::hash(&small_payload).to_hex().to_string(),
                kind: BackupEntryKind::WorldFile,
            },
        ];
        let manifest = NodeBackupManifest::build(
            "node-alpha",
            "backup-001",
            1_700_000_000_000,
            vec!["stores/game-persistence.redb".into()],
            vec!["chess-1".into()],
            vec!["inst-chess-1".into()],
            entries,
        )
        .unwrap();
        let manifest_bytes = serde_json::to_vec(&manifest).unwrap();

        let mut archive = Vec::new();
        let mut writer = IdBundleV2Writer::new(&mut archive).unwrap();
        writer
            .add_entry(
                "stores/game-persistence.redb",
                "application/octet-stream",
                big_payload.len() as u64,
                Cursor::new(&big_payload),
            )
            .unwrap();
        writer
            .add_entry(
                "worlds/chess-1/journal.jsonl",
                "application/x-ndjson",
                small_payload.len() as u64,
                Cursor::new(&small_payload),
            )
            .unwrap();
        writer
            .add_entry(
                NODE_BACKUP_MANIFEST_ENTRY,
                "application/json",
                manifest_bytes.len() as u64,
                Cursor::new(&manifest_bytes),
            )
            .unwrap();
        let _ = writer.finish().unwrap();
        (archive, big_payload, manifest)
    }

    #[test]
    fn path_safety_rejects_traversal_absolute_backslash_control_and_windows_drive() {
        assert!(is_safe_bundle_v2_path("manifest.json"));
        assert!(is_safe_bundle_v2_path("worlds/chess/journal.jsonl"));
        for bad in [
            "",
            "/etc/passwd",
            "a/",
            "a//b",
            ".",
            "..",
            "a/../b",
            "a/./b",
            r"a\b",
            "a\0b",
            "a\nb",
            "C:foo",
        ] {
            assert!(!is_safe_bundle_v2_path(bad), "should reject {bad:?}");
        }
    }

    #[test]
    fn reader_streams_multi_chunk_entry_and_verifies_manifest_parity() {
        let (archive, big_payload, expected_manifest) = build_sample_archive(160_000);
        let mut reader = IdBundleV2Reader::open_verified(Cursor::new(archive)).unwrap();
        assert_eq!(reader.entries().len(), 3);

        let manifest_bytes = reader
            .read_entry_bounded(NODE_BACKUP_MANIFEST_ENTRY, MAX_MANIFEST_ENTRY_BYTES)
            .unwrap();
        let decoded: NodeBackupManifest = serde_json::from_slice(&manifest_bytes).unwrap();
        assert_eq!(decoded, expected_manifest);
        decoded
            .verify_against_archive_entries(reader.entries())
            .unwrap();

        let mut extracted = Vec::new();
        let meta = reader
            .extract_entry_to("stores/game-persistence.redb", &mut extracted)
            .unwrap();
        assert_eq!(meta.length, big_payload.len() as u64);
        assert_eq!(extracted, big_payload);
    }

    #[test]
    fn reader_detects_toctou_tampering_during_extraction() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup.idb2");
        let (archive, big_payload, _) = build_sample_archive(70_000);
        fs::write(&path, &archive).unwrap();

        let file = File::open(&path).unwrap();
        let mut reader = IdBundleV2Reader::open_verified(file).unwrap();

        // Simulate TOCTOU tampering of the payload bytes on disk after open_verified!
        let mut tampered = archive;
        let pos = tampered
            .windows(16)
            .position(|w| w == &big_payload[1024..1040])
            .unwrap();
        tampered[pos] ^= 0xff;
        fs::write(&path, &tampered).unwrap();

        let mut sink = Vec::new();
        let err = reader
            .extract_entry_to("stores/game-persistence.redb", &mut sink)
            .unwrap_err();
        assert!(matches!(err, IdBundleError::EntryDigestMismatch { .. }));
    }

    #[test]
    fn manifest_rejects_tampered_digest_and_undeclared_extra_entries() {
        let (archive, _, mut manifest) = build_sample_archive(256);
        let reader = IdBundleV2Reader::open_verified(Cursor::new(archive)).unwrap();

        let mut bad_digest = manifest.clone();
        bad_digest.node_id = "tampered-node".into();
        assert!(matches!(
            bad_digest.verify(),
            Err(IdBundleError::ManifestDigestMismatch { .. })
        ));

        // Drop one entry from manifest while keeping valid digest -> extra archive entry rejected.
        manifest.entries.pop();
        manifest.manifest_digest = manifest.compute_digest().unwrap();
        let err = manifest
            .verify_against_archive_entries(reader.entries())
            .unwrap_err();
        assert!(matches!(err, IdBundleError::DecodeError(_)));
    }

    #[test]
    fn bagit_companion_emit_verify_and_fail_closed_on_tamper_extra_or_missing() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        fs::create_dir_all(&data_dir).unwrap();
        let archive_path = data_dir.join("node.idb2");
        let (archive, _, _) = build_sample_archive(80_000);
        fs::write(&archive_path, &archive).unwrap();

        let report = write_bagit_companion(dir.path()).unwrap();
        assert_eq!(report.payload_file_count, 1);
        assert_eq!(report.total_payload_bytes, archive.len() as u64);

        let verified = verify_bagit_companion(dir.path()).unwrap();
        assert_eq!(verified, report);

        // Extra unlisted file rejected fail-closed.
        let extra = data_dir.join("unlisted.txt");
        fs::write(&extra, b"sneaky").unwrap();
        assert!(matches!(
            verify_bagit_companion(dir.path()),
            Err(BagItError::ExtraPayloadFile(_))
        ));
        fs::remove_file(&extra).unwrap();

        // Payload byte tamper rejected fail-closed.
        let mut bytes = fs::read(&archive_path).unwrap();
        bytes[0] ^= 0x01;
        fs::write(&archive_path, &bytes).unwrap();
        assert!(matches!(
            verify_bagit_companion(dir.path()),
            Err(BagItError::DigestMismatch { .. })
        ));

        // Missing payload file rejected fail-closed.
        fs::remove_file(&archive_path).unwrap();
        assert!(matches!(
            verify_bagit_companion(dir.path()),
            Err(BagItError::MissingFile(_))
        ));
    }

    #[test]
    fn reader_and_manifest_detect_framed_media_type_tampering() {
        let (mut archive, _, manifest) = build_sample_archive(512);
        // Baseline verify_against_reader passes.
        let reader_ok = IdBundleV2Reader::open_verified(Cursor::new(archive.clone())).unwrap();
        assert_eq!(
            reader_ok.entry_media_type("stores/game-persistence.redb"),
            Some("application/octet-stream")
        );
        manifest.verify_against_reader(&reader_ok).unwrap();

        // Flip 1 byte inside entry 0's framed "application/octet-stream".
        let mt = b"application/octet-stream";
        let pos = archive.windows(mt.len()).position(|w| w == mt).unwrap();
        archive[pos] ^= 0x01;
        let reader_tampered = IdBundleV2Reader::open_verified(Cursor::new(archive)).unwrap();
        let err = manifest
            .verify_against_reader(&reader_tampered)
            .unwrap_err();
        assert!(matches!(err, IdBundleError::DecodeError(_)));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_deny_unknown_fields_tests {
    use super::*;

    #[test]
    fn node_backup_manifest_and_entry_round_trip_and_reject_unknown_field() {
        let entry = NodeBackupManifestEntry {
            name: "stores/identity.redb".to_owned(),
            media_type: "application/octet-stream".to_owned(),
            length: 42,
            blake3: "0".repeat(64),
            kind: BackupEntryKind::RedbStore,
        };
        let mut entry_val = serde_json::to_value(&entry).unwrap();
        let entry_decoded: NodeBackupManifestEntry =
            serde_json::from_value(entry_val.clone()).unwrap();
        assert_eq!(entry_decoded, entry);

        entry_val
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        let entry_err = serde_json::from_value::<NodeBackupManifestEntry>(entry_val).unwrap_err();
        assert!(
            entry_err.to_string().contains("unknown field"),
            "{entry_err}"
        );

        let manifest = NodeBackupManifest::build(
            "node-1",
            "backup-1",
            1_700_000_000_000,
            vec!["stores/identity.redb".to_owned()],
            Vec::new(),
            Vec::new(),
            vec![entry],
        )
        .unwrap();
        let mut manifest_val = serde_json::to_value(&manifest).unwrap();
        let manifest_decoded: NodeBackupManifest =
            serde_json::from_value(manifest_val.clone()).unwrap();
        assert_eq!(manifest_decoded, manifest);

        manifest_val
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        let manifest_err = serde_json::from_value::<NodeBackupManifest>(manifest_val).unwrap_err();
        assert!(
            manifest_err.to_string().contains("unknown field"),
            "{manifest_err}"
        );
    }

    #[test]
    fn bagit_report_round_trips_and_rejects_unknown_field() {
        let report = BagItReport {
            payload_file_count: 1,
            total_payload_bytes: 42,
            manifest_blake3: "1".repeat(64),
            tagmanifest_blake3: "2".repeat(64),
            verified_payload_digests: BTreeMap::new(),
        };
        let mut val = serde_json::to_value(&report).unwrap();
        let decoded: BagItReport = serde_json::from_value(val.clone()).unwrap();
        assert_eq!(decoded, report);

        val.as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<BagItReport>(val).unwrap_err();
        assert!(err.to_string().contains("unknown field"), "{err}");
    }
}
