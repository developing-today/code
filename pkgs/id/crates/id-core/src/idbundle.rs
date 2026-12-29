//! Sneakernet `IDBUNDLE` v1 archive pack, verify, and atomic import/export
//! (D4 / #13889).
//!
//! Guarantees fail-closed integrity:
//!
//! - Every payload entry carries its exact lowercase hex BLAKE3-256 digest.
//! - The bundle envelope carries a BLAKE3-256 manifest digest covering the
//!   version, bundle id, metadata, and sorted entry table.
//! - [`IdBundleV1::verify`] checks every entry digest and the manifest digest
//!   before any caller writes state, so tampered or corrupt bundles never
//!   produce partial imports.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

/// Magic header for serialized `IDBUNDLE` v1 archives.
pub const IDBUNDLE_MAGIC: &str = "IDBUNDLE/1";

/// Errors returned while packing, unpacking, verifying, or importing an
/// [`IdBundleV1`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdBundleError {
    /// Archive magic or version does not match `IDBUNDLE/1`.
    #[error("unsupported or invalid IDBUNDLE header: {0}")]
    InvalidHeader(String),
    /// JSON envelope failed to decode.
    #[error("failed to decode IDBUNDLE envelope: {0}")]
    DecodeError(String),
    /// Manifest digest mismatch (envelope or entry list tampered).
    #[error("IDBUNDLE manifest digest mismatch: expected {expected}, got {actual}")]
    ManifestDigestMismatch {
        /// Digest recorded in the bundle envelope.
        expected: String,
        /// Digest computed from the envelope contents.
        actual: String,
    },
    /// Entry payload digest mismatch (1 or more payload bytes tampered).
    #[error("IDBUNDLE entry {name:?} digest mismatch: expected {expected}, got {actual}")]
    EntryDigestMismatch {
        /// Entry logical path.
        name: String,
        /// Digest recorded in the manifest.
        expected: String,
        /// Actual BLAKE3 digest of payload bytes.
        actual: String,
    },
    /// Entry name contains empty, absolute, or `..` traversal path components.
    #[error("unsafe IDBUNDLE entry path: {0}")]
    UnsafeEntryName(String),
    /// Duplicate entry path inside one bundle.
    #[error("duplicate IDBUNDLE entry: {0}")]
    DuplicateEntry(String),
    /// Requested entry is not present in an `IDBUNDLE/2` archive.
    #[error("IDBUNDLE/2 entry not found: {0}")]
    EntryNotFound(String),
    /// An input stream did not contain the declared number of payload bytes.
    #[error("IDBUNDLE entry {name:?} length mismatch: expected {expected}, got {actual}")]
    EntryLengthMismatch {
        /// Entry logical path.
        name: String,
        /// Declared payload size.
        expected: u64,
        /// Bytes actually read before EOF.
        actual: u64,
    },
    /// Reading an entry source or writing the archive failed.
    #[error("IDBUNDLE stream I/O failed: {0}")]
    IoError(String),
}

/// One content-addressed entry inside an [`IdBundleV1`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdBundleEntry {
    /// Confined relative entry name (no leading `/`, no `..`).
    pub name: String,
    /// MIME media type (e.g., `application/octet-stream`, `text/plain`).
    pub media_type: String,
    /// Lowercase 64-hex-char BLAKE3-256 digest of `bytes`.
    pub blake3: String,
    /// Raw entry payload bytes.
    pub bytes: Vec<u8>,
}

/// Complete, self-verifying `IDBUNDLE` v1 sneakernet archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdBundleV1 {
    /// Magic format tag (`"IDBUNDLE/1"`).
    pub magic: String,
    /// Logical bundle identifier.
    pub bundle_id: String,
    /// Optional author public key / label.
    pub author: String,
    /// Content-addressed entries sorted by `name`.
    pub entries: Vec<IdBundleEntry>,
    /// BLAKE3-256 digest over `(magic, bundle_id, author, [(name, media_type, blake3)])`.
    pub manifest_blake3: String,
}

fn is_safe_entry_name(name: &str) -> bool {
    if name.is_empty() || name.starts_with('/') || name.contains('\\') {
        return false;
    }
    name.split('/').all(|seg| {
        !seg.is_empty() && seg != "." && seg != ".." && !seg.chars().any(char::is_control)
    })
}

fn has_manifest_control_chars(value: &str) -> bool {
    value.chars().any(char::is_control)
}

fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn compute_manifest_digest(
    magic: &str,
    bundle_id: &str,
    author: &str,
    entries: &[IdBundleEntry],
) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(magic.as_bytes());
    hasher.update(b"\n");
    hasher.update(bundle_id.as_bytes());
    hasher.update(b"\n");
    hasher.update(author.as_bytes());
    hasher.update(b"\n");
    for entry in entries {
        hasher.update(entry.name.as_bytes());
        hasher.update(b"\t");
        hasher.update(entry.media_type.as_bytes());
        hasher.update(b"\t");
        hasher.update(entry.blake3.as_bytes());
        hasher.update(b"\n");
    }
    hasher.finalize().to_hex().to_string()
}

impl IdBundleV1 {
    /// Pack a set of `(name, media_type, bytes)` items into a verified
    /// `IDBUNDLE` v1 archive.
    ///
    /// # Errors
    ///
    /// Rejects unsafe entry names or duplicate entry paths.
    pub fn pack(
        bundle_id: impl Into<String>,
        author: impl Into<String>,
        raw_entries: Vec<(String, String, Vec<u8>)>,
    ) -> Result<Self, IdBundleError> {
        let bundle_id = bundle_id.into();
        let author = author.into();
        if has_manifest_control_chars(&bundle_id) || has_manifest_control_chars(&author) {
            return Err(IdBundleError::InvalidHeader(
                "IDBUNDLE/1 bundle_id and author must not contain control characters".into(),
            ));
        }
        let mut by_name: BTreeMap<String, IdBundleEntry> = BTreeMap::new();
        for (name, media_type, bytes) in raw_entries {
            if !is_safe_entry_name(&name) {
                return Err(IdBundleError::UnsafeEntryName(name));
            }
            if has_manifest_control_chars(&media_type) {
                return Err(IdBundleError::DecodeError(format!(
                    "IDBUNDLE/1 entry {name:?} media_type contains control characters"
                )));
            }
            if by_name.contains_key(&name) {
                return Err(IdBundleError::DuplicateEntry(name));
            }
            let digest = blake3_hex(&bytes);
            by_name.insert(
                name.clone(),
                IdBundleEntry {
                    name,
                    media_type,
                    blake3: digest,
                    bytes,
                },
            );
        }
        let entries: Vec<IdBundleEntry> = by_name.into_values().collect();
        let manifest_blake3 =
            compute_manifest_digest(IDBUNDLE_MAGIC, &bundle_id, &author, &entries);
        Ok(Self {
            magic: IDBUNDLE_MAGIC.to_owned(),
            bundle_id,
            author,
            entries,
            manifest_blake3,
        })
    }

    /// Serialize this bundle to portable UTF-8 bytes.
    ///
    /// # Errors
    ///
    /// Returns [`IdBundleError::DecodeError`] if JSON serialization fails.
    pub fn to_bytes(&self) -> Result<Vec<u8>, IdBundleError> {
        serde_json::to_vec(self).map_err(|e| IdBundleError::DecodeError(e.to_string()))
    }

    /// Decode AND cryptographically verify an `IDBUNDLE` v1 archive before
    /// returning it.
    ///
    /// # Errors
    ///
    /// Rejects malformed archives, unsafe paths, duplicate paths, manifest
    /// digest mismatches, or any tampered entry payload.
    pub fn from_bytes_verified(bytes: &[u8]) -> Result<Self, IdBundleError> {
        let bundle: Self = crate::json_unique::from_slice_without_duplicate_keys(bytes)
            .map_err(|e| IdBundleError::DecodeError(e.to_string()))?;
        bundle.verify()?;
        Ok(bundle)
    }

    /// Verify header magic, path safety, manifest digest, and every entry's
    /// BLAKE3 payload digest.
    ///
    /// # Errors
    ///
    /// Returns the first integrity violation encountered.
    pub fn verify(&self) -> Result<(), IdBundleError> {
        if self.magic != IDBUNDLE_MAGIC {
            return Err(IdBundleError::InvalidHeader(self.magic.clone()));
        }
        if has_manifest_control_chars(&self.bundle_id) || has_manifest_control_chars(&self.author) {
            return Err(IdBundleError::InvalidHeader(
                "IDBUNDLE/1 bundle_id and author must not contain control characters".into(),
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for entry in &self.entries {
            if !is_safe_entry_name(&entry.name) {
                return Err(IdBundleError::UnsafeEntryName(entry.name.clone()));
            }
            if has_manifest_control_chars(&entry.media_type) {
                return Err(IdBundleError::DecodeError(format!(
                    "IDBUNDLE/1 entry {:?} media_type contains control characters",
                    entry.name
                )));
            }
            if !seen.insert(entry.name.as_str()) {
                return Err(IdBundleError::DuplicateEntry(entry.name.clone()));
            }
            let actual = blake3_hex(&entry.bytes);
            if actual != entry.blake3 {
                return Err(IdBundleError::EntryDigestMismatch {
                    name: entry.name.clone(),
                    expected: entry.blake3.clone(),
                    actual,
                });
            }
        }
        let actual_manifest =
            compute_manifest_digest(&self.magic, &self.bundle_id, &self.author, &self.entries);
        if actual_manifest != self.manifest_blake3 {
            return Err(IdBundleError::ManifestDigestMismatch {
                expected: self.manifest_blake3.clone(),
                actual: actual_manifest,
            });
        }
        Ok(())
    }

    /// Atomically import all verified entries into an in-memory destination map.
    /// If verification fails, `target` is left completely untouched.
    ///
    /// # Errors
    ///
    /// Returns any [`IdBundleError`] without mutating `target`.
    pub fn import_atomic_into(
        &self,
        target: &mut BTreeMap<String, Vec<u8>>,
    ) -> Result<usize, IdBundleError> {
        self.verify()?;
        let mut staged = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            staged.push((entry.name.clone(), entry.bytes.clone()));
        }
        let count = staged.len();
        for (name, bytes) in staged {
            target.insert(name, bytes);
        }
        Ok(count)
    }
}

const IDBUNDLE_V2_PREFIX: &[u8; 10] = b"IDBUNDLE\x02\0";
const IDBUNDLE_V2_INDEX_MAGIC: &[u8; 4] = b"IDX2";
const IDBUNDLE_V2_FOOTER_MAGIC: &[u8; 8] = b"IDB2END!";

#[derive(Debug)]
struct IdBundleV2IndexEntry {
    name: String,
    offset: u64,
    length: u64,
    digest: [u8; 32],
}

/// Incrementally writes the payload section of an `IDBUNDLE/2` archive.
///
/// Each entry is framed as marker, name length, media-type length, payload
/// length, name, media type, and payload. `finish` appends an `IDX2` table
/// containing each entry's offset, size and BLAKE3 digest, followed by the
/// index digest, index length and `IDB2END!` footer. Payload bytes are copied
/// through a fixed-size buffer; only entry metadata is retained in memory.
///
/// If adding an entry or finishing returns an error, discard the partially
/// written destination.
#[derive(Debug)]
pub struct IdBundleV2Writer<W> {
    destination: W,
    offset: u64,
    entries: Vec<IdBundleV2IndexEntry>,
    names: std::collections::BTreeSet<String>,
}

impl<W: std::io::Write> IdBundleV2Writer<W> {
    /// Start a binary `IDBUNDLE/2` archive in `destination`.
    pub fn new(destination: W) -> Result<Self, IdBundleError> {
        let mut writer = Self {
            destination,
            offset: 0,
            entries: Vec::new(),
            names: std::collections::BTreeSet::new(),
        };
        writer.write_bytes(IDBUNDLE_V2_PREFIX)?;
        Ok(writer)
    }

    /// Stream exactly `length` payload bytes from `source`.
    ///
    /// The source is read in fixed-size chunks and is never buffered in full.
    /// Returns an error if it reaches EOF before `length` bytes. Any bytes
    /// after that length remain unread. Entry names use the same path safety
    /// rules as `IDBUNDLE/1`.
    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    pub fn add_entry<R: std::io::Read>(
        &mut self,
        name: &str,
        media_type: &str,
        length: u64,
        mut source: R,
    ) -> Result<(), IdBundleError> {
        if !is_safe_entry_name(name) {
            return Err(IdBundleError::UnsafeEntryName(name.to_owned()));
        }
        if !self.names.insert(name.to_owned()) {
            return Err(IdBundleError::DuplicateEntry(name.to_owned()));
        }
        let name_len = u32::try_from(name.len())
            .map_err(|_| IdBundleError::DecodeError("entry name exceeds u32 length".into()))?;
        let media_type_len = u32::try_from(media_type.len())
            .map_err(|_| IdBundleError::DecodeError("media type exceeds u32 length".into()))?;
        let offset = self.offset;
        self.write_bytes(&[1])?;
        self.write_bytes(&name_len.to_le_bytes())?;
        self.write_bytes(&media_type_len.to_le_bytes())?;
        self.write_bytes(&length.to_le_bytes())?;
        self.write_bytes(name.as_bytes())?;
        self.write_bytes(media_type.as_bytes())?;

        let mut remaining = length;
        let mut hasher = blake3::Hasher::new();
        let mut buffer = vec![0_u8; 64 * 1024];
        while remaining > 0 {
            let limit = usize::try_from(remaining.min(buffer.len() as u64))
                .map_err(|_| IdBundleError::DecodeError("entry chunk length overflow".into()))?;
            let count = source
                .read(&mut buffer[..limit])
                .map_err(|error| IdBundleError::IoError(error.to_string()))?;
            if count == 0 {
                return Err(IdBundleError::EntryLengthMismatch {
                    name: name.to_owned(),
                    expected: length,
                    actual: length - remaining,
                });
            }
            hasher.update(&buffer[..count]);
            self.write_bytes(&buffer[..count])?;
            remaining -= count as u64;
        }
        self.entries.push(IdBundleV2IndexEntry {
            name: name.to_owned(),
            offset,
            length,
            digest: *hasher.finalize().as_bytes(),
        });
        Ok(())
    }

    /// Append the trailing offset index and integrity footer, returning the sink.
    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    pub fn finish(mut self) -> Result<W, IdBundleError> {
        let mut index = Vec::new();
        index.extend_from_slice(IDBUNDLE_V2_INDEX_MAGIC);
        let entry_count = u32::try_from(self.entries.len())
            .map_err(|_| IdBundleError::DecodeError("too many IDBUNDLE entries".into()))?;
        index.extend_from_slice(&entry_count.to_le_bytes());
        for entry in &self.entries {
            let name_len = u32::try_from(entry.name.len())
                .map_err(|_| IdBundleError::DecodeError("entry name exceeds u32 length".into()))?;
            index.extend_from_slice(&entry.offset.to_le_bytes());
            index.extend_from_slice(&entry.length.to_le_bytes());
            index.extend_from_slice(&name_len.to_le_bytes());
            index.extend_from_slice(entry.name.as_bytes());
            index.extend_from_slice(&entry.digest);
        }
        let index_digest = blake3::hash(&index);
        let index_len = u64::try_from(index.len())
            .map_err(|_| IdBundleError::DecodeError("index length exceeds u64".into()))?;
        self.write_bytes(&index)?;
        self.write_bytes(index_digest.as_bytes())?;
        self.write_bytes(&index_len.to_le_bytes())?;
        self.write_bytes(IDBUNDLE_V2_FOOTER_MAGIC)?;
        Ok(self.destination)
    }

    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), IdBundleError> {
        self.destination
            .write_all(bytes)
            .map_err(|error| IdBundleError::IoError(error.to_string()))?;
        self.offset = self
            .offset
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| IdBundleError::DecodeError("archive offset overflow".into()))?;
        Ok(())
    }
}

fn hex_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Metadata for one `IDBUNDLE/2` entry after successful streaming
/// verification (see [`verify_idbundle_v2`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdBundleV2VerifiedEntry {
    /// Confined relative entry name (no leading `/`, no `..`).
    pub name: String,
    /// Absolute offset of the entry's framing marker in the archive.
    pub offset: u64,
    /// Payload size in bytes (framing header and index agree).
    pub length: u64,
    /// Lowercase 64-hex-char BLAKE3-256 digest of the payload.
    pub blake3: String,
}

fn read_exact_or_decode<R: std::io::Read>(
    source: &mut R,
    buffer: &mut [u8],
    what: &str,
) -> Result<(), IdBundleError> {
    source.read_exact(buffer).map_err(|error| {
        if error.kind() == std::io::ErrorKind::UnexpectedEof {
            IdBundleError::DecodeError(format!("truncated IDBUNDLE/2 {what}"))
        } else {
            IdBundleError::IoError(error.to_string())
        }
    })
}

/// Stream-verify an `IDBUNDLE/2` archive written by [`IdBundleV2Writer`].
///
/// The footer and trailing `IDX2` index are validated first (footer magic,
/// index length, index BLAKE3 digest), then every entry is checked in
/// archive order: entries must tile the payload section contiguously from
/// the end of the prefix to the start of the index, each framing header
/// must agree with its index record (offset, payload length, name), entry
/// names must satisfy the same path-safety rules as `IDBUNDLE/1` and be
/// unique, and each payload is hashed through a fixed-size buffer — never
/// buffered in full — and compared against its index BLAKE3 digest.
///
/// Returns the verified entry metadata in archive order. Any violation is
/// a hard error; nothing is returned for a partially valid archive.
///
/// # Errors
///
/// Returns the first integrity violation encountered: invalid header or
/// footer, malformed or digest-mismatched index, unsafe or duplicate
/// entry names, framing/index disagreement, entry digest mismatch, or an
/// underlying I/O failure.
#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
pub fn verify_idbundle_v2<R: std::io::Read + std::io::Seek>(
    mut source: R,
) -> Result<Vec<IdBundleV2VerifiedEntry>, IdBundleError> {
    use std::io::{Seek, SeekFrom};

    let archive_len = source
        .seek(SeekFrom::End(0))
        .map_err(|error| IdBundleError::IoError(error.to_string()))?;
    // Smallest legal archive: prefix + IDX2 magic + entry count (0 entries)
    // + index digest + index length + footer magic.
    let minimum_len =
        (IDBUNDLE_V2_PREFIX.len() + 4 + 4 + 32 + 8 + IDBUNDLE_V2_FOOTER_MAGIC.len()) as u64;
    if archive_len < minimum_len {
        return Err(IdBundleError::InvalidHeader(format!(
            "IDBUNDLE/2 archive too short: {archive_len} bytes"
        )));
    }

    // Prefix.
    source
        .seek(SeekFrom::Start(0))
        .map_err(|error| IdBundleError::IoError(error.to_string()))?;
    let mut prefix = [0_u8; 10];
    read_exact_or_decode(&mut source, &mut prefix, "prefix")?;
    if &prefix != IDBUNDLE_V2_PREFIX {
        return Err(IdBundleError::InvalidHeader(hex_bytes(&prefix)));
    }

    // Footer tail: index digest (32) || index length (8) || footer magic (8).
    let tail_len = 32 + 8 + IDBUNDLE_V2_FOOTER_MAGIC.len() as u64;
    source
        .seek(SeekFrom::Start(archive_len - tail_len))
        .map_err(|error| IdBundleError::IoError(error.to_string()))?;
    let mut tail = vec![0_u8; usize::try_from(tail_len).unwrap_or(48)];
    read_exact_or_decode(&mut source, &mut tail, "footer")?;
    if &tail[40..] != IDBUNDLE_V2_FOOTER_MAGIC {
        return Err(IdBundleError::InvalidHeader(
            "IDBUNDLE/2 footer magic mismatch".into(),
        ));
    }
    let stored_index_digest = &tail[..32];
    let index_len = u64::from_le_bytes(
        tail[32..40]
            .try_into()
            .map_err(|_| IdBundleError::DecodeError("footer index length".into()))?,
    );
    if index_len < 8 || index_len > archive_len - minimum_len + 8 {
        return Err(IdBundleError::DecodeError(format!(
            "IDBUNDLE/2 index length out of range: {index_len}"
        )));
    }
    let index_start = archive_len - tail_len - index_len;

    // Index: read the metadata table (payloads are never buffered; the
    // index is entry metadata, exactly what the writer retains in memory).
    source
        .seek(SeekFrom::Start(index_start))
        .map_err(|error| IdBundleError::IoError(error.to_string()))?;
    let mut index = vec![
        0_u8;
        usize::try_from(index_len).map_err(|_| IdBundleError::DecodeError(
            "index length overflow".into()
        ))?
    ];
    read_exact_or_decode(&mut source, &mut index, "index")?;
    let actual_index_digest = blake3::hash(&index);
    if actual_index_digest.as_bytes() != stored_index_digest {
        return Err(IdBundleError::ManifestDigestMismatch {
            expected: hex_bytes(stored_index_digest),
            actual: actual_index_digest.to_hex().to_string(),
        });
    }
    if &index[..4] != IDBUNDLE_V2_INDEX_MAGIC {
        return Err(IdBundleError::InvalidHeader(
            "IDBUNDLE/2 index magic mismatch".into(),
        ));
    }
    let entry_count = u32::from_le_bytes(
        index[4..8]
            .try_into()
            .map_err(|_| IdBundleError::DecodeError("index entry count".into()))?,
    ) as usize;
    // Each IDX2 record occupies at least 8 (offset) + 8 (length) + 4 (name_len) + 32 (digest) = 52 bytes.
    let max_possible_entries = (index.len() - 8) / 52;
    if entry_count > max_possible_entries {
        return Err(IdBundleError::DecodeError(format!(
            "IDBUNDLE/2 index entry count {entry_count} exceeds index capacity ({max_possible_entries})"
        )));
    }
    let mut cursor = 8_usize;
    let mut index_entries: Vec<IdBundleV2IndexEntry> = Vec::with_capacity(entry_count);
    for _ in 0..entry_count {
        if cursor + 20 > index.len() {
            return Err(IdBundleError::DecodeError(
                "IDBUNDLE/2 index entry overruns index".into(),
            ));
        }
        let offset = u64::from_le_bytes(
            index[cursor..cursor + 8]
                .try_into()
                .map_err(|_| IdBundleError::DecodeError("index entry offset".into()))?,
        );
        let length = u64::from_le_bytes(
            index[cursor + 8..cursor + 16]
                .try_into()
                .map_err(|_| IdBundleError::DecodeError("index entry length".into()))?,
        );
        let name_len = u32::from_le_bytes(
            index[cursor + 16..cursor + 20]
                .try_into()
                .map_err(|_| IdBundleError::DecodeError("index entry name length".into()))?,
        ) as usize;
        cursor += 20;
        let Some(entry_end) = cursor
            .checked_add(name_len)
            .and_then(|end| end.checked_add(32))
        else {
            return Err(IdBundleError::DecodeError(
                "IDBUNDLE/2 index entry name/digest length overflow".into(),
            ));
        };
        if entry_end > index.len() {
            return Err(IdBundleError::DecodeError(
                "IDBUNDLE/2 index entry name/digest overruns index".into(),
            ));
        }
        let name = String::from_utf8(index[cursor..cursor + name_len].to_vec())
            .map_err(|error| IdBundleError::DecodeError(error.to_string()))?;
        cursor += name_len;
        let mut digest = [0_u8; 32];
        digest.copy_from_slice(&index[cursor..cursor + 32]);
        cursor += 32;
        index_entries.push(IdBundleV2IndexEntry {
            name,
            offset,
            length,
            digest,
        });
    }
    if cursor != index.len() {
        return Err(IdBundleError::DecodeError(format!(
            "IDBUNDLE/2 index has {} trailing bytes",
            index.len() - cursor
        )));
    }

    // Entries: framing + payload digests, streamed in archive order. The
    // writer emits entries contiguously; require exact tiling so no byte
    // of the payload section is unaccounted for.
    let mut verified = Vec::with_capacity(index_entries.len());
    let mut names = std::collections::BTreeSet::new();
    let mut expected_offset = IDBUNDLE_V2_PREFIX.len() as u64;
    let mut buffer = vec![0_u8; 64 * 1024];
    for entry in &index_entries {
        if !is_safe_entry_name(&entry.name) {
            return Err(IdBundleError::UnsafeEntryName(entry.name.clone()));
        }
        if !names.insert(entry.name.clone()) {
            return Err(IdBundleError::DuplicateEntry(entry.name.clone()));
        }
        if entry.offset != expected_offset {
            return Err(IdBundleError::DecodeError(format!(
                "IDBUNDLE/2 entry {:?} offset {} does not continue payload section at {}",
                entry.name, entry.offset, expected_offset
            )));
        }
        source
            .seek(SeekFrom::Start(entry.offset))
            .map_err(|error| IdBundleError::IoError(error.to_string()))?;
        let mut marker = [0_u8; 1];
        read_exact_or_decode(&mut source, &mut marker, "entry header")?;
        if marker[0] != 1 {
            return Err(IdBundleError::DecodeError(format!(
                "IDBUNDLE/2 entry {:?} has invalid framing marker {}",
                entry.name, marker[0]
            )));
        }
        let mut lens = [0_u8; 16];
        read_exact_or_decode(&mut source, &mut lens, "entry header")?;
        let name_len = u32::from_le_bytes(
            lens[..4]
                .try_into()
                .map_err(|_| IdBundleError::DecodeError("entry name length".into()))?,
        ) as usize;
        let media_type_len = u32::from_le_bytes(
            lens[4..8]
                .try_into()
                .map_err(|_| IdBundleError::DecodeError("entry media type length".into()))?,
        ) as usize;
        let framed_length = u64::from_le_bytes(
            lens[8..16]
                .try_into()
                .map_err(|_| IdBundleError::DecodeError("entry payload length".into()))?,
        );
        if framed_length != entry.length {
            return Err(IdBundleError::EntryLengthMismatch {
                name: entry.name.clone(),
                expected: entry.length,
                actual: framed_length,
            });
        }
        if name_len != entry.name.len() {
            return Err(IdBundleError::DecodeError(format!(
                "IDBUNDLE/2 framed name length {name_len} does not match index for entry {:?}",
                entry.name
            )));
        }
        let mut framed_name = vec![0_u8; name_len];
        read_exact_or_decode(&mut source, &mut framed_name, "entry name")?;
        if framed_name != entry.name.as_bytes() {
            return Err(IdBundleError::DecodeError(format!(
                "IDBUNDLE/2 framed name does not match index for entry {:?}",
                entry.name
            )));
        }
        // Skip the media type (not recorded in the index).
        source
            .seek(SeekFrom::Current(i64::try_from(media_type_len).map_err(
                |_| IdBundleError::DecodeError("media type length overflow".into()),
            )?))
            .map_err(|error| IdBundleError::IoError(error.to_string()))?;

        let mut remaining = entry.length;
        let mut hasher = blake3::Hasher::new();
        while remaining > 0 {
            let limit = usize::try_from(remaining.min(buffer.len() as u64))
                .map_err(|_| IdBundleError::DecodeError("entry chunk length overflow".into()))?;
            let count = source
                .read(&mut buffer[..limit])
                .map_err(|error| IdBundleError::IoError(error.to_string()))?;
            if count == 0 {
                return Err(IdBundleError::EntryLengthMismatch {
                    name: entry.name.clone(),
                    expected: entry.length,
                    actual: entry.length - remaining,
                });
            }
            hasher.update(&buffer[..count]);
            remaining -= count as u64;
        }
        let actual_digest = hasher.finalize();
        if actual_digest.as_bytes() != &entry.digest {
            return Err(IdBundleError::EntryDigestMismatch {
                name: entry.name.clone(),
                expected: hex_bytes(&entry.digest),
                actual: actual_digest.to_hex().to_string(),
            });
        }
        verified.push(IdBundleV2VerifiedEntry {
            name: entry.name.clone(),
            offset: entry.offset,
            length: entry.length,
            blake3: actual_digest.to_hex().to_string(),
        });
        expected_offset = entry
            .offset
            .checked_add(17)
            .and_then(|v| v.checked_add(name_len as u64))
            .and_then(|v| v.checked_add(media_type_len as u64))
            .and_then(|v| v.checked_add(entry.length))
            .ok_or_else(|| IdBundleError::DecodeError("archive offset overflow".into()))?;
    }
    if expected_offset != index_start {
        return Err(IdBundleError::DecodeError(format!(
            "IDBUNDLE/2 payload section ends at {expected_offset}, index starts at {index_start}"
        )));
    }
    Ok(verified)
}

/// Verify an `IDBUNDLE/2` archive, then stream one named payload to `destination`.
///
/// The entire archive is verified before any payload bytes are written. The
/// selected payload is hashed again while copying, so a source that changes
/// after the first verification is rejected. If this function returns an I/O
/// or integrity error after the destination has been written to, the caller
/// must discard that partial destination.
///
/// # Errors
///
/// Returns the archive verification error, [`IdBundleError::EntryNotFound`]
/// when `name` is absent, or an I/O/integrity error while copying the selected
/// entry.
#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
pub fn copy_verified_idbundle_v2_entry<R, W>(
    mut source: R,
    name: &str,
    destination: &mut W,
) -> Result<IdBundleV2VerifiedEntry, IdBundleError>
where
    R: std::io::Read + std::io::Seek,
    W: std::io::Write,
{
    use std::io::{Read, Seek, SeekFrom, Write};

    let verified = verify_idbundle_v2(&mut source)?;
    let entry = verified
        .into_iter()
        .find(|entry| entry.name == name)
        .ok_or_else(|| IdBundleError::EntryNotFound(name.to_owned()))?;

    source
        .seek(SeekFrom::Start(entry.offset))
        .map_err(|error| IdBundleError::IoError(error.to_string()))?;
    let mut marker = [0_u8; 1];
    read_exact_or_decode(&mut source, &mut marker, "entry header")?;
    if marker[0] != 1 {
        return Err(IdBundleError::DecodeError(
            "IDBUNDLE/2 entry framing changed after verification".into(),
        ));
    }
    let mut lens = [0_u8; 16];
    read_exact_or_decode(&mut source, &mut lens, "entry header")?;
    let name_len = u32::from_le_bytes(
        lens[..4]
            .try_into()
            .map_err(|_| IdBundleError::DecodeError("entry name length".into()))?,
    ) as usize;
    let media_type_len =
        u64::from(u32::from_le_bytes(lens[4..8].try_into().map_err(|_| {
            IdBundleError::DecodeError("entry media type length".into())
        })?));
    let framed_length = u64::from_le_bytes(
        lens[8..16]
            .try_into()
            .map_err(|_| IdBundleError::DecodeError("entry payload length".into()))?,
    );
    if name_len != entry.name.len() || framed_length != entry.length {
        return Err(IdBundleError::DecodeError(
            "IDBUNDLE/2 entry framing changed after verification".into(),
        ));
    }
    let mut framed_name = vec![0_u8; name_len];
    read_exact_or_decode(&mut source, &mut framed_name, "entry name")?;
    if framed_name != entry.name.as_bytes() {
        return Err(IdBundleError::DecodeError(
            "IDBUNDLE/2 entry name changed after verification".into(),
        ));
    }
    let payload_offset = entry
        .offset
        .checked_add(17)
        .and_then(|offset| offset.checked_add(name_len as u64))
        .and_then(|offset| offset.checked_add(media_type_len))
        .ok_or_else(|| IdBundleError::DecodeError("archive offset overflow".into()))?;
    source
        .seek(SeekFrom::Start(payload_offset))
        .map_err(|error| IdBundleError::IoError(error.to_string()))?;

    let mut remaining = entry.length;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    while remaining > 0 {
        let limit = usize::try_from(remaining.min(buffer.len() as u64))
            .map_err(|_| IdBundleError::DecodeError("entry chunk length overflow".into()))?;
        let count = source
            .read(&mut buffer[..limit])
            .map_err(|error| IdBundleError::IoError(error.to_string()))?;
        if count == 0 {
            return Err(IdBundleError::EntryLengthMismatch {
                name: entry.name.clone(),
                expected: entry.length,
                actual: entry.length - remaining,
            });
        }
        destination
            .write_all(&buffer[..count])
            .map_err(|error| IdBundleError::IoError(error.to_string()))?;
        hasher.update(&buffer[..count]);
        remaining -= count as u64;
    }
    let actual = hasher.finalize().to_hex().to_string();
    if actual != entry.blake3 {
        return Err(IdBundleError::EntryDigestMismatch {
            name: entry.name.clone(),
            expected: entry.blake3,
            actual,
        });
    }
    Ok(entry)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn v2_writer_streams_payload_and_records_trailing_index() {
        use std::io::Cursor;

        let mut encoded = Vec::new();
        let mut writer = IdBundleV2Writer::new(&mut encoded).unwrap();
        writer
            .add_entry(
                "notes/hello.md",
                "text/markdown",
                7,
                Cursor::new(b"# Hello"),
            )
            .unwrap();
        writer.finish().unwrap();

        assert_eq!(&encoded[..10], b"IDBUNDLE\x02\0");
        assert!(encoded.windows(7).any(|window| window == b"# Hello"));
        let index_start = encoded
            .windows(4)
            .position(|window| window == b"IDX2")
            .unwrap();
        let footer_start = encoded.len() - IDBUNDLE_V2_FOOTER_MAGIC.len();
        let index_len_start = footer_start - 8;
        let index_len = usize::try_from(u64::from_le_bytes(
            encoded[index_len_start..footer_start].try_into().unwrap(),
        ))
        .unwrap();
        assert_eq!(index_start, footer_start - 8 - 32 - index_len);
        let index = &encoded[index_start..index_start + index_len];
        assert_eq!(u32::from_le_bytes(index[4..8].try_into().unwrap()), 1);
        assert_eq!(u64::from_le_bytes(index[8..16].try_into().unwrap()), 10);
        assert_eq!(u64::from_le_bytes(index[16..24].try_into().unwrap()), 7);
        let indexed_name_len = u32::from_le_bytes(index[24..28].try_into().unwrap()) as usize;
        let indexed_name_end = 28 + indexed_name_len;
        assert_eq!(&index[28..indexed_name_end], b"notes/hello.md");
        assert_eq!(
            &index[indexed_name_end..indexed_name_end + 32],
            blake3::hash(b"# Hello").as_bytes()
        );
        let digest_start = footer_start - 8 - 32;
        assert_eq!(
            &encoded[digest_start..digest_start + 32],
            blake3::hash(index).as_bytes()
        );
        assert!(encoded.ends_with(b"IDB2END!"));
    }

    #[test]
    fn v2_writer_rejects_a_source_shorter_than_declared_length() {
        use std::io::Cursor;

        let mut encoded = Vec::new();
        let mut writer = IdBundleV2Writer::new(&mut encoded).unwrap();
        assert_eq!(
            writer.add_entry(
                "short.bin",
                "application/octet-stream",
                8,
                Cursor::new(b"1234567")
            ),
            Err(IdBundleError::EntryLengthMismatch {
                name: "short.bin".into(),
                expected: 8,
                actual: 7,
            })
        );
    }

    #[test]
    fn v2_verifier_accepts_writer_output_and_returns_metadata() {
        use std::io::Cursor;

        // Second payload crosses the 64 KiB streaming buffer boundary.
        let big: Vec<u8> = (0..150_000_u32).map(|i| (i % 251) as u8).collect();
        let mut encoded = Vec::new();
        let mut writer = IdBundleV2Writer::new(&mut encoded).unwrap();
        writer
            .add_entry(
                "notes/hello.md",
                "text/markdown",
                7,
                Cursor::new(b"# Hello"),
            )
            .unwrap();
        writer
            .add_entry(
                "data/big.bin",
                "application/octet-stream",
                big.len() as u64,
                Cursor::new(&big),
            )
            .unwrap();
        writer.finish().unwrap();

        let verified = verify_idbundle_v2(Cursor::new(&encoded)).unwrap();
        assert_eq!(verified.len(), 2);
        assert_eq!(verified[0].name, "notes/hello.md");
        assert_eq!(verified[0].offset, 10);
        assert_eq!(verified[0].length, 7);
        assert_eq!(
            verified[0].blake3,
            blake3::hash(b"# Hello").to_hex().to_string()
        );
        assert_eq!(verified[1].name, "data/big.bin");
        assert_eq!(verified[1].length, big.len() as u64);
        assert_eq!(verified[1].blake3, blake3::hash(&big).to_hex().to_string());
    }

    #[test]
    fn v2_verifier_accepts_an_empty_bundle() {
        use std::io::Cursor;

        let mut encoded = Vec::new();
        let writer = IdBundleV2Writer::new(&mut encoded).unwrap();
        writer.finish().unwrap();
        assert_eq!(verify_idbundle_v2(Cursor::new(&encoded)).unwrap(), vec![]);
    }

    #[test]
    fn v2_verifier_rejects_a_tampered_payload() {
        use std::io::Cursor;

        let mut encoded = Vec::new();
        let mut writer = IdBundleV2Writer::new(&mut encoded).unwrap();
        writer
            .add_entry("a.txt", "text/plain", 5, Cursor::new(b"abcde"))
            .unwrap();
        writer.finish().unwrap();
        // Flip the first payload byte ('a' sits after prefix + 17-byte
        // header + 5-byte name + 10-byte media type).
        let payload_start = 10 + 17 + 5 + 10;
        encoded[payload_start] ^= 0xff;
        assert!(matches!(
            verify_idbundle_v2(Cursor::new(&encoded)),
            Err(IdBundleError::EntryDigestMismatch { .. })
        ));
    }

    #[test]
    fn v2_verifier_rejects_a_tampered_index() {
        use std::io::Cursor;

        let mut encoded = Vec::new();
        let mut writer = IdBundleV2Writer::new(&mut encoded).unwrap();
        writer
            .add_entry("a.txt", "text/plain", 5, Cursor::new(b"abcde"))
            .unwrap();
        writer.finish().unwrap();
        // Flip a byte inside the index (first index byte is the IDX2 magic,
        // 48-byte footer tail + index length from the end).
        let index_start = encoded
            .windows(4)
            .position(|window| window == b"IDX2")
            .unwrap();
        encoded[index_start + 10] ^= 0xff;
        assert!(matches!(
            verify_idbundle_v2(Cursor::new(&encoded)),
            Err(IdBundleError::ManifestDigestMismatch { .. })
        ));
    }

    #[test]
    fn v2_verifier_rejects_truncated_and_bad_footer_archives() {
        use std::io::Cursor;

        let mut encoded = Vec::new();
        let mut writer = IdBundleV2Writer::new(&mut encoded).unwrap();
        writer
            .add_entry("a.txt", "text/plain", 5, Cursor::new(b"abcde"))
            .unwrap();
        writer.finish().unwrap();

        let truncated = &encoded[..encoded.len() - 20];
        assert!(verify_idbundle_v2(Cursor::new(truncated)).is_err());

        let mut bad_footer = encoded.clone();
        let last = bad_footer.len() - 1;
        bad_footer[last] ^= 0xff;
        assert!(matches!(
            verify_idbundle_v2(Cursor::new(&bad_footer)),
            Err(IdBundleError::InvalidHeader(_))
        ));
    }

    #[test]
    fn v2_copy_streams_the_verified_writer_payload_and_returns_its_digest() {
        use std::io::Cursor;

        let payload: Vec<u8> = (0..150_000_u32).map(|i| (i % 251) as u8).collect();
        let mut encoded = Vec::new();
        let mut writer = IdBundleV2Writer::new(&mut encoded).unwrap();
        writer
            .add_entry("notes/readme.txt", "text/plain", 4, Cursor::new(b"skip"))
            .unwrap();
        writer
            .add_entry(
                "data/snapshot.idexport",
                "application/vnd.id.export",
                payload.len() as u64,
                Cursor::new(&payload),
            )
            .unwrap();
        writer.finish().unwrap();

        let mut restored = Vec::new();
        let entry = copy_verified_idbundle_v2_entry(
            Cursor::new(&encoded),
            "data/snapshot.idexport",
            &mut restored,
        )
        .unwrap();

        // Oracle: the original bytes written by IdBundleV2Writer and its
        // BLAKE3 identity must be exactly what the streaming copy returns.
        assert_eq!(restored, payload);
        assert_eq!(entry.name, "data/snapshot.idexport");
        assert_eq!(entry.length, payload.len() as u64);
        assert_eq!(entry.blake3, blake3::hash(&payload).to_hex().to_string());
    }

    #[test]
    fn v2_copy_rejects_an_absent_name_before_writing_output() {
        use std::io::Cursor;

        let mut encoded = Vec::new();
        let mut writer = IdBundleV2Writer::new(&mut encoded).unwrap();
        writer
            .add_entry("present.txt", "text/plain", 3, Cursor::new(b"yes"))
            .unwrap();
        writer.finish().unwrap();

        let mut restored = Vec::new();
        assert_eq!(
            copy_verified_idbundle_v2_entry(Cursor::new(&encoded), "missing.txt", &mut restored,),
            Err(IdBundleError::EntryNotFound("missing.txt".into()))
        );
        assert_eq!(restored, [] as [u8; 0]);
    }

    #[test]
    fn v2_copy_rechecks_the_entry_digest_while_streaming() {
        use std::io::{Cursor, Read, Seek, SeekFrom};

        struct MutatingCursor {
            inner: Cursor<Vec<u8>>,
            entry_offset: u64,
            payload_offset: usize,
            entry_visits: usize,
        }

        impl Read for MutatingCursor {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                self.inner.read(buffer)
            }
        }

        impl Seek for MutatingCursor {
            fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
                let offset = self.inner.seek(position)?;
                if offset == self.entry_offset {
                    self.entry_visits += 1;
                    if self.entry_visits == 2 {
                        self.inner.get_mut()[self.payload_offset] ^= 0xff;
                    }
                }
                Ok(offset)
            }
        }

        let name = "snapshot.idexport";
        let payload = b"signed snapshot";
        let mut encoded = Vec::new();
        let mut writer = IdBundleV2Writer::new(&mut encoded).unwrap();
        writer
            .add_entry(
                name,
                "application/vnd.id.export",
                payload.len() as u64,
                Cursor::new(payload),
            )
            .unwrap();
        writer.finish().unwrap();

        let entry_offset = IDBUNDLE_V2_PREFIX.len() as u64;
        let payload_offset =
            IDBUNDLE_V2_PREFIX.len() + 17 + name.len() + "application/vnd.id.export".len();
        let source = MutatingCursor {
            inner: Cursor::new(encoded),
            entry_offset,
            payload_offset,
            entry_visits: 0,
        };
        let mut copied = Vec::new();

        assert!(matches!(
            copy_verified_idbundle_v2_entry(source, name, &mut copied),
            Err(IdBundleError::EntryDigestMismatch { .. })
        ));
        // The destination is partial/untrusted after an error and must be
        // discarded, as the API contract documents.
        assert_eq!(copied.len(), payload.len());
    }

    #[test]
    fn pack_roundtrip_and_atomic_reject_on_tamper() {
        let bundle = IdBundleV1::pack(
            "sneakernet-1",
            "alice",
            vec![
                (
                    "notes/hello.md".into(),
                    "text/markdown".into(),
                    b"# Hello".to_vec(),
                ),
                (
                    "data/blob.bin".into(),
                    "application/octet-stream".into(),
                    vec![1, 2, 3, 4],
                ),
            ],
        )
        .unwrap();
        let encoded = bundle.to_bytes().unwrap();
        let decoded = IdBundleV1::from_bytes_verified(&encoded).unwrap();
        assert_eq!(decoded, bundle);

        let mut store = BTreeMap::new();
        assert_eq!(decoded.import_atomic_into(&mut store).unwrap(), 2);
        assert_eq!(store.len(), 2);

        // Tamper 1 byte in the second entry: atomic import MUST reject and leave target untouched.
        let mut tampered = bundle;
        tampered.entries[1].bytes[0] ^= 0xff;
        let mut untouched = BTreeMap::new();
        assert!(matches!(
            tampered.import_atomic_into(&mut untouched),
            Err(IdBundleError::EntryDigestMismatch { .. })
        ));
        assert!(untouched.is_empty());
    }

    #[test]
    fn v2_verify_rejects_inflated_index_entry_count_without_oom() {
        use std::io::Cursor;

        let mut index = Vec::new();
        index.extend_from_slice(IDBUNDLE_V2_INDEX_MAGIC);
        index.extend_from_slice(&u32::MAX.to_le_bytes());
        let index_digest = blake3::hash(&index);

        let mut archive = Vec::new();
        archive.extend_from_slice(IDBUNDLE_V2_PREFIX);
        archive.extend_from_slice(&index);
        archive.extend_from_slice(index_digest.as_bytes());
        archive.extend_from_slice(&(index.len() as u64).to_le_bytes());
        archive.extend_from_slice(IDBUNDLE_V2_FOOTER_MAGIC);

        let err = verify_idbundle_v2(Cursor::new(archive)).unwrap_err();
        assert!(matches!(err, IdBundleError::DecodeError(_)), "{err:?}");
    }

    #[test]
    fn v2_verify_rejects_inflated_framed_name_len_without_oom() {
        use std::io::Cursor;

        let mut encoded = Vec::new();
        let mut writer = IdBundleV2Writer::new(&mut encoded).unwrap();
        writer
            .add_entry("a.txt", "text/plain", 3, Cursor::new(b"abc"))
            .unwrap();
        writer.finish().unwrap();

        // Corrupt the framed name_len (right after 10-byte prefix + 1-byte marker) to u32::MAX.
        let name_len_offset = IDBUNDLE_V2_PREFIX.len() + 1;
        encoded[name_len_offset..name_len_offset + 4].copy_from_slice(&u32::MAX.to_le_bytes());

        let err = verify_idbundle_v2(Cursor::new(encoded)).unwrap_err();
        assert!(matches!(err, IdBundleError::DecodeError(_)), "{err:?}");
    }

    #[test]
    fn v1_rejects_duplicate_json_keys_and_manifest_control_chars() {
        let bundle = IdBundleV1::pack(
            "sneakernet-2",
            "alice",
            vec![("a.txt".into(), "text/plain".into(), b"hello".to_vec())],
        )
        .unwrap();
        let encoded = bundle.to_bytes().unwrap();
        let mut dup = br#"{"author":"mallory","#.to_vec();
        dup.extend_from_slice(&encoded[1..]);
        let err = IdBundleV1::from_bytes_verified(&dup).unwrap_err();
        assert!(matches!(err, IdBundleError::DecodeError(_)), "{err:?}");

        assert!(matches!(
            IdBundleV1::pack("bad\nid", "alice", vec![]),
            Err(IdBundleError::InvalidHeader(_))
        ));
        assert!(matches!(
            IdBundleV1::pack("ok-id", "bad\tauthor", vec![]),
            Err(IdBundleError::InvalidHeader(_))
        ));
        assert!(matches!(
            IdBundleV1::pack(
                "ok-id",
                "alice",
                vec![("a.txt".into(), "text/plain\tbad".into(), b"x".to_vec())]
            ),
            Err(IdBundleError::DecodeError(_))
        ));
    }

    #[test]
    fn from_bytes_verified_rejects_unknown_fields_in_envelope_and_entry() {
        let bundle = IdBundleV1::pack(
            "world-1",
            "alice",
            vec![("a.txt".into(), "text/plain".into(), b"hello".to_vec())],
        )
        .unwrap();
        let encoded = bundle.to_bytes().unwrap();

        let mut extra_envelope = br#"{"unhashed_extra":"smuggled","#.to_vec();
        extra_envelope.extend_from_slice(&encoded[1..]);
        let err = IdBundleV1::from_bytes_verified(&extra_envelope).unwrap_err();
        assert!(matches!(err, IdBundleError::DecodeError(_)), "{err:?}");

        let bad_entry =
            r#"{"name":"a.txt","media_type":"text/plain","blake3":"00","bytes":[],"extra":1}"#;
        assert!(serde_json::from_str::<IdBundleEntry>(bad_entry).is_err());
    }
}
