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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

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
