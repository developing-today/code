//! The file-backed record store: where an applied ingest lives on
//! disk (slice 2 of #13787).
//!
//! Layout under the store root, one directory per DID:
//!
//! ```text
//! <root>/<did>/manifest.json            the last applied ingest's provenance manifest
//! <root>/<did>/<collection>/<rkey>.cbor the record's exact verified DAG-CBOR block bytes
//! <root>/<did>/blobs/<cid>              a fetched blob's exact bytes, named by its CID
//! ```
//!
//! The manifest is the store's memory of what it holds: [`FileRecordStore::apply_car`]
//! loads it as the previous manifest (supplying the `rev` the next
//! commit must follow and the record set to diff against), applies the
//! CAR through [`crate::apply::apply_ingest`], and only then persists
//! the new manifest — written to a temporary file and renamed over the
//! old one, so a crash mid-write never leaves a torn manifest claiming
//! a `rev` the record files do not match. Record files are the verbatim
//! blocks; their CID is recomputed on read, so a corrupted or swapped
//! file is reported, never served as the record it names.
//!
//! Path components are sanitised (`:` and friends become `_`): DIDs,
//! collections and rkeys are all drawn from alphabets where the
//! sanitisation is injective for valid values (a DID's `:` separators
//! are structural and identical for every DID of a method), and the
//! manifest — not the directory listing — is the authoritative record
//! set; listings are used only to read records back by the coordinates
//! the manifest names.

use std::fs;
use std::path::{Path, PathBuf};

use crate::apply::{ApplyOutcome, RecordStore, StoredRecord, apply_ingest};
use crate::blobs::BlobStore;
use crate::cbor::Value;
use crate::cid::Cid;
use crate::error::{Error, Result};
use crate::manifest::ProvenanceManifest;
use crate::resolve::ResolvedIdentity;

/// A [`RecordStore`] persisted as plain files under one root directory.
#[derive(Debug, Clone)]
pub struct FileRecordStore {
    root: PathBuf,
}

impl FileRecordStore {
    /// Open the store at `root`, creating the directory if needed.
    ///
    /// # Errors
    /// Returns [`Error::Store`] if the root cannot be created.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root).map_err(|e| {
            Error::Store(format!("cannot create store root {}: {e}", root.display()))
        })?;
        Ok(Self { root })
    }

    /// The store root.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn did_dir(&self, did: &str) -> PathBuf {
        self.root.join(sanitise(did))
    }

    fn manifest_path(&self, did: &str) -> PathBuf {
        self.did_dir(did).join("manifest.json")
    }

    fn record_path(&self, did: &str, collection: &str, rkey: &str) -> PathBuf {
        self.did_dir(did)
            .join(sanitise(collection))
            .join(format!("{}.cbor", sanitise(rkey)))
    }

    fn blob_path(&self, did: &str, cid: &Cid) -> PathBuf {
        // A CID's string form is base32/base58 alphanumerics — already
        // a safe single path component, and self-describing on disk.
        self.did_dir(did).join("blobs").join(cid.to_string())
    }

    /// The manifest of the last ingest applied for `did`, if any.
    ///
    /// # Errors
    /// Returns [`Error::Store`] if a manifest file exists but cannot be
    /// read or parsed.
    pub fn load_manifest(&self, did: &str) -> Result<Option<ProvenanceManifest>> {
        let path = self.manifest_path(did);
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path)
            .map_err(|e| Error::Store(format!("cannot read manifest {}: {e}", path.display())))?;
        let manifest: ProvenanceManifest = serde_json::from_slice(&bytes).map_err(|e| {
            Error::Store(format!(
                "manifest {} is not valid JSON: {e}",
                path.display()
            ))
        })?;
        if manifest.did != did {
            return Err(Error::Store(format!(
                "manifest {} is for {}, not {did}",
                path.display(),
                manifest.did
            )));
        }
        Ok(Some(manifest))
    }

    /// Persist `manifest` as the last-applied ingest for its DID,
    /// atomically (temporary file + rename in the same directory).
    ///
    /// # Errors
    /// Returns [`Error::Store`] on any filesystem failure.
    pub fn save_manifest(&self, manifest: &ProvenanceManifest) -> Result<()> {
        let dir = self.did_dir(&manifest.did);
        fs::create_dir_all(&dir).map_err(|e| {
            Error::Store(format!(
                "cannot create DID directory {}: {e}",
                dir.display()
            ))
        })?;
        let json = serde_json::to_string_pretty(manifest)?;
        let tmp = dir.join("manifest.json.tmp");
        fs::write(&tmp, json)
            .map_err(|e| Error::Store(format!("cannot write {}: {e}", tmp.display())))?;
        let path = self.manifest_path(&manifest.did);
        fs::rename(&tmp, &path).map_err(|e| {
            Error::Store(format!(
                "cannot rename {} over {}: {e}",
                tmp.display(),
                path.display()
            ))
        })?;
        Ok(())
    }

    /// Verify and apply a repo CAR for `identity` into this store,
    /// diffing against the stored manifest and persisting the new one
    /// on success. This is the whole slice-2 pipeline in one call:
    /// resolve (done by the caller) → verify → apply → persist.
    ///
    /// # Errors
    /// Returns the ingest error for an unverifiable CAR or `rev`
    /// regression, and [`Error::Store`] for persistence failures. On
    /// error the stored manifest is unchanged, so the same CAR can be
    /// retried once the failure is fixed.
    pub fn apply_car(
        &mut self,
        identity: &ResolvedIdentity,
        car_bytes: &[u8],
    ) -> Result<ApplyOutcome> {
        let previous = self.load_manifest(&identity.did)?;
        let outcome = apply_ingest(self, identity, car_bytes, previous.as_ref())?;
        self.save_manifest(&outcome.manifest)?;
        Ok(outcome)
    }
}

impl RecordStore for FileRecordStore {
    fn put_record(&mut self, did: &str, record: &StoredRecord) -> Result<()> {
        let path = self.record_path(did, &record.collection, &record.rkey);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                Error::Store(format!(
                    "cannot create record directory {}: {e}",
                    parent.display()
                ))
            })?;
        }
        fs::write(&path, &record.bytes)
            .map_err(|e| Error::Store(format!("cannot write record {}: {e}", path.display())))?;
        Ok(())
    }

    fn delete_record(&mut self, did: &str, collection: &str, rkey: &str) -> Result<()> {
        let path = self.record_path(did, collection, rkey);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Error::Store(format!(
                "cannot delete record {}: {e}",
                path.display()
            ))),
        }
    }

    fn get_record(&self, did: &str, collection: &str, rkey: &str) -> Result<Option<StoredRecord>> {
        let path = self.record_path(did, collection, rkey);
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path)
            .map_err(|e| Error::Store(format!("cannot read record {}: {e}", path.display())))?;
        let cid = Cid::for_bytes(&bytes);
        let value = Value::decode_exact(&bytes)
            .map_err(|e| Error::Store(format!("record {} does not decode: {e}", path.display())))?;
        Ok(Some(StoredRecord {
            collection: collection.to_string(),
            rkey: rkey.to_string(),
            cid,
            bytes,
            value,
        }))
    }

    fn list_records(&self, did: &str) -> Result<Vec<StoredRecord>> {
        // The manifest is the authoritative record set: list exactly
        // what the last applied ingest vouches for, read back by name.
        let Some(manifest) = self.load_manifest(did)? else {
            return Ok(Vec::new());
        };
        let mut records = Vec::new();
        for record in &manifest.records {
            if record.deleted {
                continue;
            }
            let stored = self
                .get_record(did, &record.collection, &record.rkey)?
                .ok_or_else(|| {
                    Error::Store(format!(
                        "manifest lists {}/{} but its record file is missing",
                        record.collection, record.rkey
                    ))
                })?;
            if stored.cid != record.cid {
                return Err(Error::Store(format!(
                    "record file for {}/{} hashes to {}, manifest says {}",
                    record.collection, record.rkey, stored.cid, record.cid
                )));
            }
            records.push(stored);
        }
        Ok(records)
    }
}

impl BlobStore for FileRecordStore {
    fn put_blob(&mut self, did: &str, cid: &Cid, bytes: &[u8]) -> Result<()> {
        // The CID is the content address: refuse bytes that do not
        // hash to it, so the blob directory can never hold a blob
        // under a name its bytes do not earn.
        let actual = Cid::for_bytes(bytes);
        if actual != *cid {
            return Err(Error::Blob(format!(
                "refusing to store bytes hashing to {actual} under blob {cid}"
            )));
        }
        let path = self.blob_path(did, cid);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                Error::Blob(format!(
                    "cannot create blob directory {}: {e}",
                    parent.display()
                ))
            })?;
        }
        fs::write(&path, bytes)
            .map_err(|e| Error::Blob(format!("cannot write blob {}: {e}", path.display())))?;
        Ok(())
    }

    fn get_blob(&self, did: &str, cid: &Cid) -> Result<Option<Vec<u8>>> {
        let path = self.blob_path(did, cid);
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path)
            .map_err(|e| Error::Blob(format!("cannot read blob {}: {e}", path.display())))?;
        if Cid::for_bytes(&bytes) != *cid {
            return Err(Error::Blob(format!(
                "blob file {} does not hash to {cid}",
                path.display()
            )));
        }
        Ok(Some(bytes))
    }
}

/// Map a DID / collection / rkey to a single safe path component:
/// `[A-Za-z0-9._-]` pass through, everything else becomes `_`.
fn sanitise(component: &str) -> String {
    component
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn sanitise_maps_dids_and_keeps_collections() {
        assert_eq!(sanitise("did:plc:abc123"), "did_plc_abc123");
        assert_eq!(sanitise("app.bsky.feed.post"), "app.bsky.feed.post");
        assert_eq!(sanitise("a/b\\c"), "a_b_c");
    }

    /// Oracle: manifest save/load round-trips through a fresh store
    /// handle (the restart case), a manifest for another DID is
    /// refused, and a missing manifest is `None`, not an error.
    #[test]
    fn manifest_roundtrips_and_binds_to_its_did() {
        let dir = tempfile_dir("manifest");
        let store = FileRecordStore::open(&dir).unwrap();
        assert!(store.load_manifest("did:plc:subject").unwrap().is_none());

        let manifest = ProvenanceManifest {
            did: "did:plc:subject".to_string(),
            handle: Some("alice.example.com".to_string()),
            pds_endpoint: "https://pds.example.com".to_string(),
            repo_key: "did:key:ztest".to_string(),
            commit_cid: Cid::for_bytes(b"commit"),
            data_cid: Cid::for_bytes(b"data"),
            rev: "3jzfcijpj2z2a".to_string(),
            records: Vec::new(),
        };
        store.save_manifest(&manifest).unwrap();

        let reopened = FileRecordStore::open(&dir).unwrap();
        assert_eq!(
            reopened.load_manifest("did:plc:subject").unwrap(),
            Some(manifest)
        );
        assert!(
            reopened.load_manifest("did:plc:other").unwrap().is_none(),
            "another DID has no manifest in this store"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Oracle: record put/get/delete through the file store returns the
    /// exact bytes written, and get after delete is `None`.
    #[test]
    fn record_files_roundtrip() {
        let dir = tempfile_dir("records");
        let mut store = FileRecordStore::open(&dir).unwrap();
        let value = Value::Map(vec![("text".to_string(), Value::Text("hi".to_string()))]);
        let bytes = value.encode_canonical().unwrap();
        let record = StoredRecord {
            collection: "app.bsky.feed.post".to_string(),
            rkey: "3jzfcijpj2z2a".to_string(),
            cid: Cid::for_bytes(&bytes),
            bytes,
            value,
        };
        store.put_record("did:plc:subject", &record).unwrap();
        let back = store
            .get_record("did:plc:subject", "app.bsky.feed.post", "3jzfcijpj2z2a")
            .unwrap()
            .unwrap();
        assert_eq!(back, record);
        store
            .delete_record("did:plc:subject", "app.bsky.feed.post", "3jzfcijpj2z2a")
            .unwrap();
        assert!(
            store
                .get_record("did:plc:subject", "app.bsky.feed.post", "3jzfcijpj2z2a")
                .unwrap()
                .is_none()
        );
        // Deleting again is not an error (idempotent deletion marks).
        store
            .delete_record("did:plc:subject", "app.bsky.feed.post", "3jzfcijpj2z2a")
            .unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    fn tempfile_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "id-import-atproto-store-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }
}
