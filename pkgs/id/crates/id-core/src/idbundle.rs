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
        let mut by_name: BTreeMap<String, IdBundleEntry> = BTreeMap::new();
        for (name, media_type, bytes) in raw_entries {
            if !is_safe_entry_name(&name) {
                return Err(IdBundleError::UnsafeEntryName(name));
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
        let bundle_id = bundle_id.into();
        let author = author.into();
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
        let bundle: Self =
            serde_json::from_slice(bytes).map_err(|e| IdBundleError::DecodeError(e.to_string()))?;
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
        let mut seen = std::collections::BTreeSet::new();
        for entry in &self.entries {
            if !is_safe_entry_name(&entry.name) {
                return Err(IdBundleError::UnsafeEntryName(entry.name.clone()));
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
        let mut buffer = [0_u8; 64 * 1024];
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
        let index_len =
            u64::from_le_bytes(encoded[index_len_start..footer_start].try_into().unwrap()) as usize;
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
}
